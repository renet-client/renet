// Differential-test shim for renet-render: loads a map with the original
// CMap/CLayers, builds the original CMapRenderer (game/map/*) over the
// original CGraphics_Threaded (recording backend) and CTextRender, runs an
// op program (loads, renders, envelope evaluations, ...) and serializes every
// command buffer plus the returned values into a byte log that the Rust side
// reproduces. The recording backend, its serializer and the font storage are
// copied from crates/text-parity/cpp/shim.cpp.
#include <base/io.h>
#include <base/str.h>
#include <game/gamecore.h>
#include <engine/shared/map.h>
#include <game/client/animstate.h>
#include <game/client/render.h>
#include <game/layers.h>
#include <game/map/envelope_extrema.h>
#include <game/map/map_renderer.h>
#include <game/map/render_map.h>
#include <memory>
#include <optional>
#include <engine/storage.h>
#include <engine/textrender.h>
#include <base/time.h>

#include <chrono>
#include <cstdio>
#include <map>
#include <base/mem.h>
#include <engine/client/graphics_threaded.h>
#include <engine/gfx/image_manipulation.h>
#include <engine/graphics.h>
#include <engine/kernel.h>
#include <engine/shared/config.h>

#include <generated/client_data.h>

#include <cstdint>
#include <new>
#include <cstring>
#include <string>
#include <vector>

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


// ---- map rendering environment ----

// IStorage for CMap::Load: absolute paths are opened as given
class CMapStorage : public IStorage
{
public:
	int NumPaths() const override { return 0; }
	void ListDirectory(int, const char *, FS_LISTDIR_CALLBACK, void *) override {}
	void ListDirectoryInfo(int, const char *, FS_LISTDIR_CALLBACK_FILEINFO, void *) override {}
	IOHANDLE OpenFile(const char *pFilename, int Flags, int, char *pBuffer = nullptr, int BufferSize = 0) override
	{
		if(pBuffer && BufferSize > 0)
			str_copy(pBuffer, pFilename, BufferSize);
		return io_open(pFilename, Flags);
	}
	bool FileExists(const char *, int) override { return false; }
	bool FolderExists(const char *, int) override { return false; }
	bool ReadFile(const char *, int, void **, unsigned *) override { return false; }
	char *ReadFileStr(const char *, int) override { return nullptr; }
	bool RetrieveTimes(const char *, int, time_t *, time_t *) override { return false; }
	bool CalculateHashes(const char *, int, SHA256_DIGEST *, unsigned *) override { return false; }
	bool FindFile(const char *, const char *, int, char *, int) override { return false; }
	size_t FindFiles(const char *, const char *, int, std::set<std::string> *) override { return 0; }
	bool RemoveFile(const char *, int) override { return false; }
	bool RemoveFolder(const char *, int) override { return false; }
	bool RenameFile(const char *, const char *, int) override { return false; }
	bool CreateFolder(const char *, int) override { return false; }
	void GetCompletePath(int, const char *, char *pBuffer, unsigned BufferSize) override { str_copy(pBuffer, "", BufferSize); }
	bool RemoveBinaryFile(const char *) override { return false; }
	bool RenameBinaryFile(const char *, const char *) override { return false; }
	const char *GetBinaryPath(const char *pFilename, char *pBuffer, unsigned BufferSize) override
	{
		str_copy(pBuffer, pFilename, BufferSize);
		return pBuffer;
	}
	const char *GetBinaryPathAbsolute(const char *pFilename, char *pBuffer, unsigned BufferSize) override
	{
		str_copy(pBuffer, pFilename, BufferSize);
		return pBuffer;
	}
};

int64_t g_TimeGet = 0;

// texture slots of the fake map images (bit i of the mask: slot kind valid)
enum
{
	TEX_MAP = 0,
	TEX_ENTITIES,
	TEX_ENTITIES_SWITCH,
	TEX_SPEEDUP_ARROW,
	TEX_TUNE_COLORS,
	TEX_OVERLAY_BOTTOM,
	TEX_OVERLAY_TOP,
	TEX_OVERLAY_CENTER,
	TEX_DATA_SPEEDUP_ARROW,
	NUM_TEX_KINDS,
};

class CFakeMapImages : public IMapImages
{
public:
	std::vector<IGraphics::CTextureHandle> m_vMap;
	IGraphics::CTextureHandle m_aKinds[NUM_TEX_KINDS];
	int m_Calls = 0;

	IGraphics::CTextureHandle Get(int Index) const override { return m_vMap[Index]; }
	int Num() const override { return m_vMap.size(); }
	IGraphics::CTextureHandle GetEntities(EMapImageEntityLayerType Type) override
	{
		U32(0xE7000000 | Type);
		return m_aKinds[Type == MAP_IMAGE_ENTITY_LAYER_TYPE_SWITCH ? TEX_ENTITIES_SWITCH : TEX_ENTITIES];
	}
	IGraphics::CTextureHandle GetSpeedupArrow() override { U32(0xE7000010); return m_aKinds[TEX_SPEEDUP_ARROW]; }
	IGraphics::CTextureHandle GetTuneColors() override { U32(0xE7000011); return m_aKinds[TEX_TUNE_COLORS]; }
	IGraphics::CTextureHandle GetOverlayBottom() override { U32(0xE7000012); return m_aKinds[TEX_OVERLAY_BOTTOM]; }
	IGraphics::CTextureHandle GetOverlayTop() override { U32(0xE7000013); return m_aKinds[TEX_OVERLAY_TOP]; }
	IGraphics::CTextureHandle GetOverlayCenter() override { U32(0xE7000014); return m_aKinds[TEX_OVERLAY_CENTER]; }
};

// CEnvelopeState::EnvelopeEval (game/client/components/envelope_state.cpp)
class CShimEnvelopeState : public IEnvelopeEval
{
public:
	std::shared_ptr<CMapBasedEnvelopePointAccess> m_pEnvelopePoints;
	std::chrono::nanoseconds m_CachedTime{0};

	void EnvelopeEval(int TimeOffsetMillis, int EnvelopeIndex, ColorRGBA &Result, size_t Channels) const override
	{
		if(EnvelopeIndex < 0)
			return;
		const std::vector<const CMapItemEnvelope *> &vpEnvelopes = m_pEnvelopePoints->Envelopes();
		if(EnvelopeIndex >= (int)vpEnvelopes.size())
			return;
		const CMapItemEnvelope *pEnvelope = vpEnvelopes[EnvelopeIndex];
		if(pEnvelope->m_Channels <= 0)
			return;
		Channels = std::min({Channels, (size_t)pEnvelope->m_Channels, (size_t)CEnvPoint::MAX_CHANNELS});
		m_pEnvelopePoints->SetPointsRange(pEnvelope->m_StartPoint, pEnvelope->m_NumPoints);
		if(m_pEnvelopePoints->NumPoints() == 0)
			return;
		CRenderMap::RenderEvalEnvelope(m_pEnvelopePoints.get(), m_CachedTime + std::chrono::milliseconds(TimeOffsetMillis), Result, Channels);
	}
};

int64_t I64(const int32_t *p) { return (int64_t)(((uint64_t)(uint32_t)p[1] << 32) | (uint32_t)p[0]); }

} // namespace

// stand-ins for base/time.cpp: the test drives the clocks
std::chrono::nanoseconds time_get_nanoseconds() { return std::chrono::nanoseconds(g_ClockNs); }
int64_t time_get() { return g_TimeGet; }
int64_t time_get_impl() { return g_TimeGet; }
void set_new_tick() {}
void str_timestamp(char *buffer, int buffer_size) { snprintf(buffer, buffer_size, "2000-01-01_00-00-00"); }
void str_timestamp_format(char *buffer, int buffer_size, const char *format) { snprintf(buffer, buffer_size, "2000-01-01_00-00-00"); }

// game/gamecore.cpp's StrToInts/IntsToStr (copied from crates/parity/cpp/map.cpp)
void StrToInts(int *pInts, size_t NumInts, const char *pStr)
{
	dbg_assert(NumInts > 0, "StrToInts: NumInts invalid");
	const size_t StrSize = str_length(pStr) + 1;
	dbg_assert(StrSize <= NumInts * sizeof(int), "StrToInts: string truncated");

	for(size_t i = 0; i < NumInts; i++)
	{
		char aBuf[sizeof(int)] = {0, 0, 0, 0};
		for(size_t c = 0; c < sizeof(int) && i * sizeof(int) + c < StrSize; c++)
		{
			aBuf[c] = pStr[i * sizeof(int) + c];
		}
		pInts[i] = ((aBuf[0] + 128) << 24) | ((aBuf[1] + 128) << 16) | ((aBuf[2] + 128) << 8) | (aBuf[3] + 128);
	}
	pInts[NumInts - 1] &= 0xFFFFFF00;
}

bool IntsToStr(const int *pInts, size_t NumInts, char *pStr, size_t StrSize)
{
	dbg_assert(NumInts > 0, "IntsToStr: NumInts invalid");
	dbg_assert(StrSize >= NumInts * sizeof(int), "IntsToStr: StrSize invalid");

	size_t StrIndex = 0;
	for(size_t IntIndex = 0; IntIndex < NumInts; IntIndex++)
	{
		const int CurrentInt = pInts[IntIndex];
		pStr[StrIndex] = ((CurrentInt >> 24) & 0xff) - 128;
		StrIndex++;
		pStr[StrIndex] = ((CurrentInt >> 16) & 0xff) - 128;
		StrIndex++;
		pStr[StrIndex] = ((CurrentInt >> 8) & 0xff) - 128;
		StrIndex++;
		pStr[StrIndex] = (CurrentInt & 0xff) - 128;
		StrIndex++;
	}
	pStr[StrIndex - 1] = '\0';

	if(str_utf8_check(pStr))
	{
		return true;
	}
	pStr[0] = '\0';
	return false;
}

IGraphicsBackend *CreateGraphicsBackend(TTranslateFunc &&TranslateFunc)
{
	g_pBackend = new CRecordingBackend();
	return g_pBackend;
}

extern "C" {

// caps: 7 backend flags, canvas w/h; cfg: screen w/h, number of map images,
// texture kind mask, CLayers InitializeTilemapSkip
void cpp_render_run(const int32_t *pCaps, const int32_t *pCfg, const char *pFontDir, const char *pMapPath, const uint8_t *pProgram, size_t ProgramSize, uint8_t **ppOut, size_t *pOutSize)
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
	const int NumImages = pCfg[2];
	const int TexMask = pCfg[3];
	const bool InitSkip = pCfg[4];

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
	CTextKernel Kernel;
	Kernel.m_pGraphics = G;
	Kernel.m_pStorage = &FontStorage;
	IEngineTextRender *pTR = CreateEngineTextRender();
	CKernel::Attach(pTR, &Kernel);
	pTR->Init();
	ITextRender *T = pTR;
	{
		const std::vector<uint8_t> *pIndex = FontFile(g_FontDir + "/index.json");
		g_IndexJson = pIndex ? std::string(pIndex->begin(), pIndex->end()) : "<missing>";
		U8(T->LoadFonts());
	}

	// textures: 1x1, one per map image and kind
	CFakeMapImages Images;
	int TexCounter = 0;
	auto LoadTex = [&]() {
		CImageInfo Img;
		Img.m_Width = 1;
		Img.m_Height = 1;
		Img.m_Format = CImageInfo::FORMAT_RGBA;
		Img.Allocate();
		Img.m_pData[0] = TexCounter++;
		Img.m_pData[1] = 0;
		Img.m_pData[2] = 0;
		Img.m_pData[3] = 255;
		IGraphics::CTextureHandle h = G->LoadTextureRawMove(Img, 0, nullptr);
		return h;
	};
	for(int i = 0; i < NumImages; i++)
		Images.m_vMap.push_back((TexMask & (1 << TEX_MAP)) ? LoadTex() : IGraphics::CTextureHandle());
	for(int k = TEX_ENTITIES; k < NUM_TEX_KINDS; k++)
		Images.m_aKinds[k] = (TexMask & (1 << k)) ? LoadTex() : IGraphics::CTextureHandle();
	g_pData->m_aImages[IMAGE_SPEEDUP_ARROW].m_Id = Images.m_aKinds[TEX_DATA_SPEEDUP_ARROW];

	CMapStorage MapStorage;
	CMap Map;
	bool Loaded = Map.Load(&MapStorage, pMapPath, IStorage::TYPE_ABSOLUTE);
	U32(0xE1000000);
	U8(Loaded);
	if(Loaded)
	{
		CLayers Layers;
		Layers.Init(&Map, false, InitSkip);
		CShimEnvelopeState EnvState;
		EnvState.m_pEnvelopePoints = std::make_shared<CMapBasedEnvelopePointAccess>(&Map);
		CRenderMap RenderMap;
		RenderMap.Init(G, T);
		CMapRenderer MapRenderer;
		MapRenderer.OnInit(G, T, &RenderMap);
		CMapBasedEnvelopePointAccess Points(&Map);
		CTuneColorMapper Mapper;
		CRenderTools Tools;
		std::vector<IGraphics::CTextureHandle> vTeeTex;

		for(const SOp &Op : Parse(pProgram, ProgramSize))
		{
			const int32_t *I = Op.m_aI.data();
			const float *F = Op.m_aF.data();
			U32(0xE0000000 | Op.m_Op);
			switch(Op.m_Op)
			{
			case 1:
			{
				std::optional<FCallbackMapRendererInit> Callback;
				if(I[2])
					Callback = [](int GroupId, int NumGroups, int LayerId, int NumLayers) {
						U32(0xE2000000);
						I32(GroupId);
						I32(NumGroups);
						I32(LayerId);
						I32(NumLayers);
					};
				MapRenderer.Load((ERenderType)I[0], &Layers, &Images, &EnvState, Callback, I[1]);
				break;
			}
			case 2:
			{
				CRenderLayerParams Params;
				Params.m_RenderType = I[0];
				Params.m_EntityOverlayVal = I[1];
				Params.m_RenderText = I[2];
				Params.m_RenderInvalidTiles = I[3];
				Params.m_RenderTileBorder = I[4];
				Params.m_DebugRenderGroupClips = I[5];
				Params.m_DebugRenderQuadClips = I[6];
				Params.m_DebugRenderClusterClips = I[7];
				Params.m_DebugRenderTileClips = I[8];
				g_Config.m_ClTextEntitiesSize = I[9];
				g_Config.m_GfxTextOverlay = I[10];
				g_Config.m_GfxNoclip = I[11];
				g_Config.m_ClBackgroundShowTilesLayers = I[12];
				g_Config.m_GfxHighDetail = I[13];
				g_Config.m_ClShowQuads = I[14];
				g_TimeGet = I64(I + 15);
				EnvState.m_CachedTime = std::chrono::nanoseconds(I64(I + 17));
				Params.m_Center = vec2(F[0], F[1]);
				Params.m_Zoom = F[2];
				MapRenderer.Render(Params);
				break;
			}
			case 3: G->MapScreen(CScreenRect(vec2(F[0], F[1]), vec2(F[2], F[3]))); break;
			case 4: G->Swap(); break;
			case 5: MapRenderer.Clear(); break;
			case 6:
			{
				EnvState.m_CachedTime = std::chrono::nanoseconds(I64(I + 3));
				ColorRGBA Result(F[0], F[1], F[2], F[3]);
				EnvState.EnvelopeEval(I[1], I[0], Result, I[2]);
				Color(Result);
				break;
			}
			case 7:
			{
				CEnvelopeExtrema Extrema(&Map);
				for(int e = -2; e < I[0]; e++)
				{
					const auto &X = Extrema.GetExtrema(e);
					U8(X.m_Available);
					U8(X.m_Rotating);
					I32(X.m_Minima.x);
					I32(X.m_Minima.y);
					I32(X.m_Maxima.x);
					I32(X.m_Maxima.y);
				}
				break;
			}
			case 8: RenderMap.RenderTile(I[0], I[1], I[2], F[0], ColorRGBA(F[1], F[2], F[3], F[4])); break;
			case 9: RenderMap.RenderTileRectangle(I[0], I[1], I[2], I[3], I[4], I[5], F[0], ColorRGBA(F[1], F[2], F[3], F[4])); break;
			case 10:
			{
				Points.SetPointsRange(I[0], I[1]);
				I32(Points.StartPoint());
				I32(Points.NumPoints());
				I32(Points.NumPointsMax());
				if(Points.NumPoints() > 0 && Points.GetPoint(0) == nullptr)
				{
					U32(0xEEEEEEEE); // null dereference in the original
					break;
				}
				ColorRGBA Result(F[0], F[1], F[2], F[3]);
				CRenderMap::RenderEvalEnvelope(&Points, std::chrono::nanoseconds(I64(I + 3)), Result, I[2]);
				Color(Result);
				break;
			}
			case 11:
			{
				if(I[0] == 0)
					Mapper.Reset();
				else
				{
					uint8_t Index = Mapper.TuneNumberToColorIndex(I[1]);
					U8(Index);
					Color(Mapper.TuneColorIndexToColor(Index));
					Color(Mapper.TuneColorIndexToColor(I[2]));
				}
				break;
			}
			case 12: RenderMap.RenderDebugClip(F[0], F[1], F[2], F[3], ColorRGBA(F[4], F[5], F[6], F[7]), F[8], "dbg"); break;
			case 20:
			{
				Tools.Init(G, T);
				for(int k = 0; k < 16; k++)
					vTeeTex.push_back(LoadTex());
				break;
			}
			case 21:
			{
				auto Tex = [&](int i) { return i < 0 ? IGraphics::CTextureHandle() : vTeeTex[i]; };
				CAnimState Anim;
				mem_zero(&Anim, sizeof(Anim));
				const CAnimState *pAnim = &Anim;
				if(I[1] == 0)
					pAnim = CAnimState::GetIdle();
				else
				{
					Anim.Set(&g_pData->m_aAnimations[I[2]], F[0]);
					if(I[1] == 2)
						Anim.Add(&g_pData->m_aAnimations[I[3]], F[1], F[2]);
				}
				CTeeRenderInfo Info;
				Info.ApplyColors(I[5], I[6], I[7]);
				Info.m_GotAirJump = I[8];
				Info.m_FeetFlipped = I[9];
				g_Config.m_ClDummy = I[10];
				g_Config.m_ClFatSkins = I[11];
				g_Config.m_ClAirjumpindicator = I[12];
				auto Skin = [&](CSkin::CSkinTextures &S, const int32_t *p) {
					S.m_Body = Tex(p[0]);
					S.m_BodyOutline = Tex(p[1]);
					S.m_Feet = Tex(p[2]);
					S.m_FeetOutline = Tex(p[3]);
					S.m_Hands = Tex(p[4]);
					S.m_HandsOutline = Tex(p[5]);
					for(int e = 0; e < 6; e++)
						S.m_aEyes[e] = Tex(p[6 + e]);
				};
				Skin(Info.m_OriginalRenderSkin, I + 13);
				Skin(Info.m_ColorableRenderSkin, I + 25);
				auto Metric = [&](CSkin::CSkinMetricVariable &M, const int32_t *p) {
					M.m_Width.m_Value = p[0];
					M.m_Height.m_Value = p[1];
					M.m_OffsetX.m_Value = p[2];
					M.m_OffsetY.m_Value = p[3];
					M.m_MaxWidth.m_Value = p[4];
					M.m_MaxHeight.m_Value = p[5];
				};
				Metric(Info.m_SkinMetrics.m_Body, I + 37);
				Metric(Info.m_SkinMetrics.m_Feet, I + 43);
				for(int d = 0; d < 2; d++)
				{
					const int32_t *p = I + 49 + d * 21;
					const float *c = F + 9 + d * 28;
					auto &S = Info.m_aSixup[d];
					for(int k = 0; k < 6; k++)
					{
						S.m_aOriginalTextures[k] = Tex(p[k]);
						S.m_aColorableTextures[k] = Tex(p[6 + k]);
						S.m_aUseCustomColors[k] = p[12 + k];
						S.m_aColors[k] = ColorRGBA(c[k * 4], c[k * 4 + 1], c[k * 4 + 2], c[k * 4 + 3]);
					}
					S.m_HatTexture = Tex(p[18]);
					S.m_BotTexture = Tex(p[19]);
					S.m_HatSpriteIndex = p[20];
					S.m_BotColor = ColorRGBA(c[24], c[25], c[26], c[27]);
				}
				Info.m_Size = F[3];
				vec2 Dir(F[4], F[5]);
				vec2 Pos(F[6], F[7]);
				if(I[0] == 0)
					Tools.RenderTee(pAnim, &Info, I[4], Dir, Pos, F[8]);
				else if(I[0] == 1)
					Tools.RenderIdleTeeAtCenter(&Info, Pos, I[4], Dir, F[8]);
				else
				{
					vec2 Off;
					float W, H;
					CRenderTools::GetRenderTeeBodySize(pAnim, &Info, Off, W, H);
					F32(Off.x);
					F32(Off.y);
					F32(W);
					F32(H);
					CRenderTools::GetRenderTeeFeetSize(pAnim, &Info, Off, W, H);
					F32(Off.x);
					F32(Off.y);
					F32(W);
					F32(H);
					CRenderTools::GetRenderTeeOffsetToRenderedTee(pAnim, &Info, Off);
					F32(Off.x);
					F32(Off.y);
					U8(Info.Valid());
					Color(Info.m_ColorBody);
					Color(Info.m_ColorFeet);
				}
				break;
			}
			case 22:
				g_pData->m_aImages[IMAGE_CURSOR].m_Id = vTeeTex[I[0]];
				Tools.RenderCursor(vec2(F[0], F[1]), F[2]);
				break;
			case 23:
			{
				g_pData->m_aImages[I[0]].m_Id = vTeeTex[I[2]];
				CUIRect Rect;
				Rect.x = F[0];
				Rect.y = F[1];
				Rect.w = F[2];
				Rect.h = F[3];
				ColorRGBA Col(F[4], F[5], F[6], F[7]);
				Tools.RenderIcon(I[0], I[1], &Rect, I[3] ? &Col : nullptr);
				break;
			}
			case 24: Color(CRenderTools::GetPingTextColor(I[0])); break;
			case 25:
			{
				CAnimState Anim;
				mem_zero(&Anim, sizeof(Anim));
				Anim.Set(&g_pData->m_aAnimations[I[0]], F[0]);
				if(I[1] >= 0)
					Anim.Add(&g_pData->m_aAnimations[I[1]], F[1], F[2]);
				for(const CAnimKeyframe *k : {Anim.GetBody(), Anim.GetBackFoot(), Anim.GetFrontFoot(), Anim.GetAttach()})
				{
					F32(k->m_Time);
					F32(k->m_X);
					F32(k->m_Y);
					F32(k->m_Angle);
				}
				break;
			}
			default: U32(0xBADBAD00 | Op.m_Op); break;
			}
		}
		MapRenderer.Clear();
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

void cpp_render_free(uint8_t *p) { free(p); }
}
