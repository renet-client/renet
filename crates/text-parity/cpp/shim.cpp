// Differential-test shim for renet-text: runs an op program against the
// original CTextRender (engine/client/text.cpp) drawing through the original
// CGraphics_Threaded with a recording backend, and serializes every command
// buffer it receives plus the text renderer's return values into a byte log
// that the Rust side reproduces. The recording backend and its serializer
// are copied from crates/graphics-parity/cpp/shim.cpp.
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

// cursor encoding: ints flags, line_count, glyph_count, char_count, max_lines,
// selection mode, selection start/end, cursor mode, force cursor, cursor char,
// length, split count, then (char index, length) per split; floats start x/y,
// line width, x, y, font size, line spacing, selection height factor, press
// x/y, release x/y, max character height, longest line width, then one color
// per split.
const int CURSOR_INTS = 13;
const int CURSOR_FLOATS = 14;

int ReadCursor(const int32_t *I, const float *F, CTextCursor &C)
{
	C.m_Flags = I[0];
	C.m_LineCount = I[1];
	C.m_GlyphCount = I[2];
	C.m_CharCount = I[3];
	C.m_MaxLines = I[4];
	C.m_CalculateSelectionMode = (ETextCursorSelectionMode)I[5];
	C.m_SelectionStart = I[6];
	C.m_SelectionEnd = I[7];
	C.m_CursorMode = (ETextCursorCursorMode)I[8];
	C.m_ForceCursorRendering = I[9];
	C.m_CursorCharacter = I[10];
	int Length = I[11];
	int NumSplits = I[12];
	C.m_StartX = F[0];
	C.m_StartY = F[1];
	C.m_LineWidth = F[2];
	C.m_X = F[3];
	C.m_Y = F[4];
	C.m_FontSize = F[5];
	C.m_LineSpacing = F[6];
	C.m_SelectionHeightFactor = F[7];
	C.m_PressMouse = vec2(F[8], F[9]);
	C.m_ReleaseMouse = vec2(F[10], F[11]);
	C.m_MaxCharacterHeight = F[12];
	C.m_LongestLineWidth = F[13];
	for(int i = 0; i < NumSplits; i++)
		C.m_vColorSplits.emplace_back(I[CURSOR_INTS + i * 2], I[CURSOR_INTS + i * 2 + 1], Col(F + CURSOR_FLOATS + i * 4));
	return Length;
}

void LogCursor(const CTextCursor &C)
{
	U32(0xE1000000);
	I32(C.m_Flags);
	I32(C.m_LineCount);
	I32(C.m_GlyphCount);
	// after an ellipsis the original's char count is address dependent (UB)
	I32((C.m_Truncated && (C.m_Flags & TEXTFLAG_ELLIPSIS_AT_END)) ? -12345 : C.m_CharCount);
	I32(C.m_MaxLines);
	F32(C.m_StartX);
	F32(C.m_StartY);
	F32(C.m_LineWidth);
	F32(C.m_X);
	F32(C.m_Y);
	F32(C.m_MaxCharacterHeight);
	F32(C.m_LongestLineWidth);
	F32(C.m_FontSize);
	F32(C.m_AlignedFontSize);
	F32(C.m_LineSpacing);
	F32(C.m_AlignedLineSpacing);
	I32(C.m_SelectionStart);
	I32(C.m_SelectionEnd);
	I32(C.m_CursorCharacter);
	F32(C.m_CursorRenderedPosition.x);
	F32(C.m_CursorRenderedPosition.y);
	U8(C.m_Truncated);
	U64(C.m_vColorSplits.size());
	for(const auto &S : C.m_vColorSplits)
	{
		I32(S.m_CharIndex);
		I32(S.m_Length);
		Color(S.m_Color);
	}
}

void LogBox(const STextBoundingBox &B)
{
	F32(B.m_X);
	F32(B.m_Y);
	F32(B.m_W);
	F32(B.m_H);
}

} // namespace

// stand-ins for base/time.cpp: the test drives the clock
std::chrono::nanoseconds time_get_nanoseconds() { return std::chrono::nanoseconds(g_ClockNs); }
void str_timestamp(char *buffer, int buffer_size) { snprintf(buffer, buffer_size, "2000-01-01_00-00-00"); }
void str_timestamp_format(char *buffer, int buffer_size, const char *format) { snprintf(buffer, buffer_size, "2000-01-01_00-00-00"); }

IGraphicsBackend *CreateGraphicsBackend(TTranslateFunc &&TranslateFunc)
{
	g_pBackend = new CRecordingBackend();
	return g_pBackend;
}

extern "C" {

// caps: 7 backend flags, canvas w/h; cfg: screen w/h
void cpp_text_run(const int32_t *pCaps, const int32_t *pCfg, const char *pFontDir, int64_t Clock, const uint8_t *pProgram, size_t ProgramSize, uint8_t **ppOut, size_t *pOutSize)
{
	g_Log.clear();
	g_FontDir = pFontDir;
	g_ClockNs = Clock;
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

	static CNullKernel s_NullKernel;
	void *pMem = calloc(1, sizeof(CGraphics_Threaded));
	CGraphics_Threaded *pG = new(pMem) CGraphics_Threaded();
	CKernel::Attach(pG, &s_NullKernel);
	IGraphics *G = pG;
	U32(0xC0000000);
	I32(pG->Init());
	I32(G->ScreenWidth());
	I32(G->ScreenHeight());

	CFontStorage Storage;
	CTextKernel Kernel;
	Kernel.m_pGraphics = G;
	Kernel.m_pStorage = &Storage;
	IEngineTextRender *pTR = CreateEngineTextRender();
	CKernel::Attach(pTR, &Kernel);
	pTR->Init();
	ITextRender *T = pTR;

	std::vector<STextContainerIndex> vSlots(8);

	for(const SOp &Op : Parse(pProgram, ProgramSize))
	{
		const int32_t *I = Op.m_aI.data();
		const float *F = Op.m_aF.data();
		std::string Text(Op.m_aB.begin(), Op.m_aB.end());
		const char *pText = Text.c_str();
		U32(0xE0000000 | Op.m_Op);
		switch(Op.m_Op)
		{
		case 1:
			g_IndexJson = Text;
			U8(T->LoadFonts());
			break;
		case 2: T->SetRenderFlags(I[0]); break;
		case 3: T->SetFontPreset((EFontPreset)I[0]); break;
		case 4: T->SetFontLanguageVariant(pText); break;
		case 5: T->TextColor(Col(F)); break;
		case 6: T->TextOutlineColor(Col(F)); break;
		case 7: T->TextSelectionColor(Col(F)); break;
		case 8:
		{
			G->MapScreen(CScreenRect(vec2(F[0], F[1]), vec2(F[2], F[3])));
			break;
		}
		case 9: T->Text(F[0], F[1], F[2], pText, F[3]); break;
		case 10:
		{
			float Height, Aligned, MaxH;
			int Lines;
			STextSizeProperties Props;
			Props.m_pHeight = &Height;
			Props.m_pAlignedFontSize = &Aligned;
			Props.m_pMaxCharacterHeightInLine = &MaxH;
			Props.m_pLineCount = &Lines;
			F32(T->TextWidth(F[0], pText, I[0], F[1], I[1], Props));
			F32(Height);
			F32(Aligned);
			F32(MaxH);
			I32(Lines);
			break;
		}
		case 11: LogBox(T->TextBoundingBox(F[0], pText, I[0], F[1], F[2], I[1])); break;
		case 12:
		{
			CTextCursor C;
			int Length = ReadCursor(I, F, C);
			T->TextEx(&C, pText, Length);
			LogCursor(C);
			break;
		}
		case 13:
		case 14:
		case 15:
		case 16:
		case 17:
		{
			STextContainerIndex &Slot = vSlots[I[0]];
			CTextCursor C;
			int Length = ReadCursor(I + 1, F, C);
			if(Op.m_Op == 13)
			{
				if(Slot.Valid())
				{
					U32(0xEEEEEEEE);
					break;
				}
				U8(T->CreateTextContainer(Slot, &C, pText, Length));
			}
			else if(Op.m_Op == 14 || Op.m_Op == 17)
			{
				if(!Slot.Valid())
				{
					U32(0xEEEEEEEE);
					break;
				}
				if(Op.m_Op == 14)
					T->AppendTextContainer(Slot, &C, pText, Length);
				else
					T->RecreateTextContainerSoft(Slot, &C, pText, Length);
			}
			else if(Op.m_Op == 15)
				U8(T->CreateOrAppendTextContainer(Slot, &C, pText, Length));
			else
				T->RecreateTextContainer(Slot, &C, pText, Length);
			U8(Slot.Valid());
			LogCursor(C);
			break;
		}
		case 18: T->DeleteTextContainer(vSlots[I[0]]); break;
		case 19:
		case 20:
		case 21:
		case 22:
		{
			STextContainerIndex &Slot = vSlots[I[0]];
			if(!Slot.Valid())
			{
				U32(0xEEEEEEEE);
				break;
			}
			if(Op.m_Op == 19)
				T->UploadTextContainer(Slot);
			else if(Op.m_Op == 20)
				T->RenderTextContainer(Slot, Col(F), Col(F + 4));
			else if(Op.m_Op == 21)
				T->RenderTextContainer(Slot, Col(F), Col(F + 4), F[8], F[9]);
			LogBox(T->GetBoundingBoxTextContainer(Slot));
			break;
		}
		case 23: I32(T->AdjustFontSize(pText, I[0], I[1], I[2])); break;
		case 24: F32(T->GetGlyphOffsetX(I[0], (char)I[1])); break;
		case 25: I32(T->CalculateTextWidth(pText, I[0], I[1], I[2])); break;
		case 26:
		{
			CImageInfo Img;
			Img.m_Width = I[0];
			Img.m_Height = I[1];
			Img.m_Format = (CImageInfo::EImageFormat)I[2];
			Img.Allocate();
			mem_zero(Img.m_pData, Img.DataSize());
			T->UploadEntityLayerText(Img, I[3], I[4], pText, I[5], F[0], F[1], I[6]);
			Blob(Img.m_pData, Img.DataSize());
			Img.Free();
			break;
		}
		case 27: g_ClockNs = (int64_t)(((uint64_t)(uint32_t)I[1] << 32) | (uint32_t)I[0]); break;
		case 28: G->Swap(); break;
		case 29:
			Color(T->GetTextColor());
			Color(T->GetTextOutlineColor());
			Color(T->GetTextSelectionColor());
			U32(T->GetRenderFlags());
			break;
		default: U32(0xBADBAD00 | Op.m_Op); break;
		}
	}
	for(auto &Slot : vSlots)
		T->DeleteTextContainer(Slot);
	T->OnPreWindowResize();
	T->OnWindowResize();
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

void cpp_text_free(uint8_t *p) { free(p); }
}
