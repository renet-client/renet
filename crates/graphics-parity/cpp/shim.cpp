// Differential-test shim for renet-graphics: runs an op program against the
// original CGraphics_Threaded with a recording backend, and serializes every
// command buffer it receives (plus the interpreter's return values) into a
// byte log that the Rust side reproduces.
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

SBufferContainerInfo ContainerInfo(const int32_t *pI, const std::vector<int> &vBos)
{
	SBufferContainerInfo Info;
	Info.m_Stride = pI[0];
	Info.m_VertBufferBindingIndex = pI[1] < 0 ? -1 : vBos[pI[1]];
	int n = pI[2];
	for(int i = 0; i < n; i++)
	{
		const int32_t *a = pI + 3 + i * 5;
		SBufferContainerInfo::SAttribute Attr;
		Attr.m_DataTypeCount = a[0];
		Attr.m_Type = a[1];
		Attr.m_Normalized = a[2];
		Attr.m_pOffset = (void *)(uintptr_t)a[3];
		Attr.m_FuncType = a[4];
		Info.m_vAttributes.push_back(Attr);
	}
	return Info;
}

CImageInfo MakeImage(int w, int h, int Format, const uint8_t *pData)
{
	CImageInfo Img;
	Img.m_Width = w;
	Img.m_Height = h;
	Img.m_Format = (CImageInfo::EImageFormat)Format;
	Img.Allocate();
	memcpy(Img.m_pData, pData, Img.DataSize());
	return Img;
}

void ImageResult(const CImageInfo &Img)
{
	U64(Img.m_Width);
	U64(Img.m_Height);
	I32((int)Img.m_Format);
	Blob(Img.m_pData, Img.m_pData ? Img.DataSize() : 0);
}

} // namespace

IGraphicsBackend *CreateGraphicsBackend(TTranslateFunc &&TranslateFunc)
{
	g_pBackend = new CRecordingBackend();
	return g_pBackend;
}

extern "C" {

// caps: 7 flags, then canvas w/h, cutout l/r; cfg: quad_as_triangle, screen_w, screen_h, fullscreen, borderless, vsync, fsaa
void cpp_graphics_run(const int32_t *pCaps, const int32_t *pCfg, const uint8_t *pProgram, size_t ProgramSize, uint8_t **ppOut, size_t *pOutSize)
{
	g_Log.clear();
	g_Fake.m_UseTrianglesAsQuad = pCaps[0];
	g_Fake.m_TileBuffering = pCaps[1];
	g_Fake.m_QuadBuffering = pCaps[2];
	g_Fake.m_TextBuffering = pCaps[3];
	g_Fake.m_QuadContainerBuffering = pCaps[4];
	g_Fake.m_Uses2DTextureArrays = pCaps[5];
	g_Fake.m_TextureArraysSupport = pCaps[6];
	g_Fake.m_CanvasWidth = pCaps[7];
	g_Fake.m_CanvasHeight = pCaps[8];
	g_Fake.m_CutoutLeft = pCaps[9];
	g_Fake.m_CutoutRight = pCaps[10];

	mem_zero(&g_Config, sizeof(g_Config));
	g_Config.m_GfxQuadAsTriangle = pCfg[0];
	g_Config.m_GfxScreenWidth = pCfg[1];
	g_Config.m_GfxScreenHeight = pCfg[2];
	g_Config.m_GfxFullscreen = pCfg[3];
	g_Config.m_GfxBorderless = pCfg[4];
	g_Config.m_GfxVsync = pCfg[5];
	g_Config.m_GfxFsaaSamples = pCfg[6];
	g_Config.m_GfxGLMajor = 3;
	g_Config.m_GfxGLMinor = 3;

	static CNullKernel s_Kernel;
	// zeroed storage: members the constructor leaves uninitialized (m_aTexture,
	// m_aColor, m_CurIndex, m_aVertices) start as zero, like the Rust defaults
	void *pMem = calloc(1, sizeof(CGraphics_Threaded));
	CGraphics_Threaded *pG = new(pMem) CGraphics_Threaded();
	CKernel::Attach(pG, &s_Kernel);
	IGraphics *G = pG;
	U32(0xC0000000);
	I32(pG->Init());
	I32(G->ScreenWidth());
	I32(G->ScreenHeight());
	F32(G->ScreenHiDPIScale());

	std::vector<IGraphics::CTextureHandle> vTex;
	std::vector<int> vQc, vBo, vBc;
	std::vector<std::pair<IGraphics::CTextureHandle, IGraphics::CTextureHandle>> vText;
	ColorRGBA ReadColor(0, 0, 0, 0);
	bool PendingRead = false;

	for(const SOp &Op : Parse(pProgram, ProgramSize))
	{
		const int32_t *I = Op.m_aI.data();
		const float *F = Op.m_aF.data();
		const uint8_t *B = Op.m_aB.data();
		int nF = Op.m_aF.size();
		switch(Op.m_Op)
		{
		case 1: G->QuadsBegin(); break;
		case 2: G->QuadsEnd(); break;
		case 3: G->SetColor(Col(F)); break;
		case 4: G->SetColor4(Col(F), Col(F + 4), Col(F + 8), Col(F + 12)); break;
		case 5: G->QuadsSetSubset(F[0], F[1], F[2], F[3]); break;
		case 6: G->QuadsSetSubsetFree(F[0], F[1], F[2], F[3], F[4], F[5], F[6], F[7], I[0]); break;
		case 7: G->QuadsSetRotation(F[0]); break;
		case 8:
		{
			std::vector<IGraphics::CQuadItem> v;
			for(int i = 0; i + 3 < nF; i += 4)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3]);
			G->QuadsDrawTL(v.data(), v.size());
			break;
		}
		case 9:
		{
			std::vector<IGraphics::CQuadItem> v;
			for(int i = 0; i + 3 < nF; i += 4)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3]);
			G->QuadsDraw(v.data(), v.size());
			U32(0xE0000009);
			for(auto &q : v)
			{
				F32(q.m_X);
				F32(q.m_Y);
			}
			break;
		}
		case 10:
		{
			std::vector<IGraphics::CFreeformItem> v;
			for(int i = 0; i + 7 < nF; i += 8)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3], F[i + 4], F[i + 5], F[i + 6], F[i + 7]);
			G->QuadsDrawFreeform(v.data(), v.size());
			break;
		}
		case 11: G->LinesBegin(); break;
		case 12: G->LinesEnd(); break;
		case 13:
		{
			std::vector<IGraphics::CLineItem> v;
			for(int i = 0; i + 3 < nF; i += 4)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3]);
			G->LinesDraw(v.data(), v.size());
			break;
		}
		case 14: G->SetColor2(Col(F), Col(F + 4)); break;
		case 15: G->TrianglesBegin(); break;
		case 16: G->TrianglesEnd(); break;
		case 17: G->QuadsTex3DBegin(); break;
		case 18: G->QuadsTex3DEnd(); break;
		case 19:
		{
			std::vector<IGraphics::CQuadItem> v;
			for(int i = 0; i + 3 < nF; i += 4)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3]);
			G->QuadsTex3DDrawTL(v.data(), v.size());
			break;
		}
		case 20: G->ClipEnable(I[0], I[1], I[2], I[3]); break;
		case 21: G->ClipDisable(); break;
		case 22: G->BlendNone(); break;
		case 23: G->BlendNormal(); break;
		case 24: G->BlendAdditive(); break;
		case 25: G->WrapNormal(); break;
		case 26: G->WrapClamp(); break;
		case 27: G->MapScreen(CScreenRect(vec2(F[0], F[1]), vec2(F[2], F[3]))); break;
		case 28:
			if(I[0] < 0)
				G->TextureClear();
			else
				G->TextureSet(vTex[I[0]]);
			break;
		case 29:
		case 30:
		{
			CImageInfo Img = MakeImage(I[0], I[1], I[2], B);
			IGraphics::CTextureHandle h = Op.m_Op == 29 ? G->LoadTextureRaw(Img, I[3], I[4] ? "tex" : nullptr) : G->LoadTextureRawMove(Img, I[3], I[4] ? "tex" : nullptr);
			Img.Free();
			U32(0xE0000000 | Op.m_Op);
			I32(h.Id());
			vTex.push_back(h);
			break;
		}
		case 31: G->UnloadTexture(&vTex[I[0]]); break;
		case 32: G->Clear(F[0], F[1], F[2], I[0]); break;
		case 33: G->DrawRect(F[0], F[1], F[2], F[3], Col(F + 4), I[0], F[8]); break;
		case 34: G->DrawRect4(F[0], F[1], F[2], F[3], Col(F + 4), Col(F + 8), Col(F + 12), Col(F + 16), I[0], F[20]); break;
		case 35: G->DrawCircle(F[0], F[1], F[2], I[0]); break;
		case 36:
		{
			std::string s((const char *)B, Op.m_aB.size());
			G->QuadsText(F[0], F[1], F[2], s.c_str());
			break;
		}
		case 37: G->DrawRectExt(F[0], F[1], F[2], F[3], F[4], I[0]); break;
		case 38: G->DrawRectExt4(F[0], F[1], F[2], F[3], Col(F + 4), Col(F + 8), Col(F + 12), Col(F + 16), F[20], I[0]); break;
		case 39:
		{
			int c = G->CreateQuadContainer(I[0]);
			U32(0xE0000027);
			I32(c);
			vQc.push_back(c);
			break;
		}
		case 40:
		{
			std::vector<IGraphics::CQuadItem> v;
			for(int i = 0; i + 3 < nF; i += 4)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3]);
			U32(0xE0000028);
			I32(G->QuadContainerAddQuads(vQc[I[0]], v.data(), v.size()));
			break;
		}
		case 41:
		{
			std::vector<IGraphics::CFreeformItem> v;
			for(int i = 0; i + 7 < nF; i += 8)
				v.emplace_back(F[i], F[i + 1], F[i + 2], F[i + 3], F[i + 4], F[i + 5], F[i + 6], F[i + 7]);
			U32(0xE0000029);
			I32(G->QuadContainerAddQuads(vQc[I[0]], v.data(), v.size()));
			break;
		}
		case 42: G->QuadContainerUpload(vQc[I[0]]); break;
		case 43: G->QuadContainerChangeAutomaticUpload(vQc[I[0]], I[1]); break;
		case 44: G->QuadContainerReset(vQc[I[0]]); break;
		case 45: G->DeleteQuadContainer(vQc[I[0]]); break;
		case 46: G->RenderQuadContainer(vQc[I[0]], I[1], I[2], I[3]); break;
		case 47: G->RenderQuadContainerEx(vQc[I[0]], I[1], I[2], F[0], F[1], F[2], F[3]); break;
		case 48:
		{
			std::vector<IGraphics::SRenderSpriteInfo> v;
			for(int i = 0; i + 3 < nF; i += 4)
				v.push_back({vec2(F[i], F[i + 1]), F[i + 2], F[i + 3]});
			G->RenderQuadContainerAsSpriteMultiple(vQc[I[0]], I[1], v.size(), v.data());
			break;
		}
		case 49:
		{
			int b;
			if(I[1])
			{
				void *p = malloc(Op.m_aB.size() ? Op.m_aB.size() : 1);
				memcpy(p, B, Op.m_aB.size());
				b = G->CreateBufferObject(Op.m_aB.size(), p, I[0], true);
			}
			else
				b = G->CreateBufferObject(Op.m_aB.size(), (void *)B, I[0], false);
			U32(0xE0000031);
			I32(b);
			vBo.push_back(b);
			break;
		}
		case 50:
			if(I[2])
			{
				void *p = malloc(Op.m_aB.size() ? Op.m_aB.size() : 1);
				memcpy(p, B, Op.m_aB.size());
				G->RecreateBufferObject(vBo[I[0]], Op.m_aB.size(), p, I[1], true);
			}
			else
				G->RecreateBufferObject(vBo[I[0]], Op.m_aB.size(), (void *)B, I[1], false);
			break;
		case 51: G->DeleteBufferObject(vBo[I[0]]); break;
		case 52:
		{
			SBufferContainerInfo Info = ContainerInfo(I, vBo);
			int c = G->CreateBufferContainer(&Info);
			U32(0xE0000034);
			I32(c);
			vBc.push_back(c);
			break;
		}
		case 53: G->DeleteBufferContainer(vBc[I[0]], I[1]); break;
		case 54:
		{
			SBufferContainerInfo Info = ContainerInfo(I + 1, vBo);
			pG->UpdateBufferContainerInternal(vBc[I[0]], &Info);
			break;
		}
		case 55: G->IndicesNumRequiredNotify(I[0]); break;
		case 56:
		{
			int n = I[1];
			std::vector<char *> vOff;
			std::vector<unsigned> vCnt;
			for(int i = 0; i < n; i++)
			{
				vOff.push_back((char *)(uintptr_t)(uint32_t)I[2 + i]);
				vCnt.push_back(I[2 + n + i]);
			}
			G->RenderTileLayer(I[0], Col(F), vOff.data(), vCnt.data(), n);
			break;
		}
		case 57: G->RenderBorderTiles(I[0], Col(F), (char *)(uintptr_t)(uint32_t)I[1], vec2(F[4], F[5]), vec2(F[6], F[7]), I[2]); break;
		case 58:
		{
			std::vector<SQuadRenderInfo> v;
			for(int i = 0; i + 7 < nF; i += 8)
				v.push_back({ColorRGBA(F[i], F[i + 1], F[i + 2], F[i + 3]), vec2(F[i + 4], F[i + 5]), F[i + 6], F[i + 7]});
			G->RenderQuadLayer(I[0], v.data(), I[1], I[2], I[3]);
			break;
		}
		case 59: G->RenderText(I[0], I[1], I[2], I[3], I[4], Col(F), Col(F + 4)); break;
		case 60:
			G->Swap();
			if(PendingRead)
			{
				U32(0xE000003C);
				Color(ReadColor);
				PendingRead = false;
			}
			break;
		case 61: G->SelectSprite(I[0], I[1]); break;
		case 62: G->SelectSprite7(I[0], I[1]); break;
		case 63: G->DrawSprite(F[0], F[1], F[2]); break;
		case 64: G->DrawSprite(F[0], F[1], F[2], F[3]); break;
		case 65:
		{
			int r;
			int c = vQc[I[0]];
			switch(I[1])
			{
			case 0: r = G->QuadContainerAddSprite(c, F[0], F[1], F[2]); break;
			case 1: r = G->QuadContainerAddSprite(c, F[0]); break;
			case 2: r = G->QuadContainerAddSprite(c, F[0], F[1]); break;
			default: r = G->QuadContainerAddSprite(c, F[0], F[1], F[2], F[3]); break;
			}
			U32(0xE0000041);
			I32(r);
			break;
		}
		case 66:
		{
			size_t sz = (size_t)I[0] * I[1];
			uint8_t *pText = (uint8_t *)malloc(sz ? sz : 1);
			uint8_t *pOutline = (uint8_t *)malloc(sz ? sz : 1);
			memcpy(pText, B, sz);
			memcpy(pOutline, B + sz, sz);
			IGraphics::CTextureHandle a, b;
			bool ok = G->LoadTextTextures(I[0], I[1], a, b, pText, pOutline);
			if(!ok)
			{
				free(pText);
				free(pOutline);
			}
			U32(0xE0000042);
			U8(ok);
			I32(a.Id());
			I32(b.Id());
			vText.emplace_back(a, b);
			break;
		}
		case 67:
		{
			auto &p = vText[I[0]];
			G->UpdateTextTexture(I[1] ? p.second : p.first, I[2], I[3], I[4], I[5], (uint8_t *)B, false);
			break;
		}
		case 68: G->UnloadTextTextures(vText[I[0]].first, vText[I[0]].second); break;
		case 69: G->ChangeColorOfQuadVertices(I[0], I[1], I[2], I[3], I[4]); break;
		case 70: G->QuadsEndKeepVertices(); break;
		case 71: G->QuadsDrawCurrentVertices(I[0]); break;
		case 72:
		{
			int c = G->CreateRectQuadContainer(F[0], F[1], F[2], F[3], F[4], I[0]);
			U32(0xE0000048);
			I32(c);
			vQc.push_back(c);
			break;
		}
		case 73:
			U32(0xE0000049);
			U8(G->SetVSync(I[0]));
			break;
		case 74:
		{
			CImageInfo Img = MakeImage(I[0], I[1], I[2], B);
			std::optional<CImageInfo> Fallback;
			if(I[4])
				Fallback = MakeImage(I[0], I[1], I[2], B + Img.DataSize());
			IGraphics::CTextureHandle h = G->LoadSpriteTexture(Img, Fallback, &g_pData->m_aSprites[I[3]]);
			U32(0xE000004A);
			I32(h.Id());
			U8(G->IsSpriteTextureFullyTransparent(Img, &g_pData->m_aSprites[I[3]]));
			vTex.push_back(h);
			Img.Free();
			if(Fallback)
				Fallback->Free();
			break;
		}
		case 75: G->UpdateViewport(I[0], I[1], I[2], I[3], I[4]); break;
		case 76:
			g_pBackend->m_ViewportW = I[3];
			g_pBackend->m_ViewportH = I[4];
			G->GotResized(I[0], I[1], I[2]);
			U32(0xE000004C);
			I32(G->ScreenWidth());
			I32(G->ScreenHeight());
			F32(G->ScreenHiDPIScale());
			I32(G->WindowWidth());
			break;
		case 77: G->MapScreenToInterface(F[0], F[1], F[2]); break;
		case 78:
		{
			CImageInfo Img = MakeImage(I[0], I[1], I[2], B);
			bool r = G->CheckImageDivisibility("ctx", Img, I[3], I[4], I[5]);
			U32(0xE000004E);
			U8(r);
			ImageResult(Img);
			Img.Free();
			break;
		}
		case 79:
		{
			CImageInfo Img;
			Img.m_Width = I[0];
			Img.m_Height = I[1];
			Img.m_Format = (CImageInfo::EImageFormat)I[2];
			U32(0xE000004F);
			U8(G->IsImageFormatRgba("ctx", Img));
			break;
		}
		case 80:
		{
			CImageInfo Img;
			bool r = G->LoadPng(Img, B, Op.m_aB.size(), "png");
			U32(0xE0000050);
			U8(r);
			if(r)
				ImageResult(Img);
			Img.Free();
			break;
		}
		case 81: G->WarnPngliteIncompatibleImages(I[0]); break;
		case 82:
		{
			uint32_t Count = 0;
			bool r = G->SetMultiSampling(I[0], Count);
			U32(0xE0000052);
			U8(r);
			U32(Count);
			break;
		}
		case 83:
			G->ReadPixel(ivec2(I[0], I[1]), &ReadColor);
			PendingRead = true;
			break;
		case 84:
		{
			IGraphics::CQuadItem q(F[0], F[1], F[2], F[3]);
			U32(0xE0000054);
			CScreenRect r = G->GetScreen();
			F32(r.m_TopLeft.x);
			F32(r.m_TopLeft.y);
			F32(r.m_BottomRight.x);
			F32(r.m_BottomRight.y);
			break;
		}
		default: U32(0xBADBAD00 | Op.m_Op); break;
		}
	}
	// flush what is left
	G->Swap();
	U32(0xD0000000);
	while(auto W = G->CurrentWarning())
	{
		Str(W->m_aWarningMsg);
	}
	pG->Shutdown();
	pG->~CGraphics_Threaded();
	free(pMem);
	*ppOut = (uint8_t *)malloc(g_Log.size());
	memcpy(*ppOut, g_Log.data(), g_Log.size());
	*pOutSize = g_Log.size();
}

void cpp_graphics_free(uint8_t *p) { free(p); }
}
