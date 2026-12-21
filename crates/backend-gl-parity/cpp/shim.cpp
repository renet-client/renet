// Differential-test shim for renet-backend-gl: offscreen GLX windows on Xvfb,
// the original CCommandProcessorFragment_OpenGL3_3 driven with commands that
// the Rust side serialized, framebuffer capture, log capture and the pure
// functions (GLSL line parsing, driver block list) of the original.
#include <GL/glew.h>

#include <base/log.h>
#include <base/logger.h>
#include <base/mem.h>
#include <base/io.h>
#include <base/str.h>

#include <engine/client/backend/glsl_shader_compiler.h>
#include <engine/client/backend/opengl/backend_opengl3.h>
#include <engine/client/backend/opengl/opengl_sl.h>
#include <engine/client/blocklist_driver.h>
#include <engine/shared/config.h>
#include <engine/storage.h>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <map>
#include <string>
#include <vector>

CConfig g_Config;

extern "C" void cpp_backendgl_trace_install_glew();
// glx.c
extern "C" int tw_glx_open_display(const char *pName);
extern "C" void *tw_glx_window_open(int x, int y, int w, int h);
extern "C" void tw_glx_window_close(void *p);
extern "C" int tw_glx_make_current(void *p);
extern "C" void tw_glx_swap(void *p);
extern "C" int tw_glx_swap_interval(int Interval);
extern "C" int cpp_backendgl_swap_interval(void *p, int Interval);

namespace {

std::vector<uint8_t> g_Out;
void Put(const void *p, size_t n) { g_Out.insert(g_Out.end(), (const uint8_t *)p, (const uint8_t *)p + n); }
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

void TakeOut(uint8_t **ppOut, size_t *pSize)
{
	*pSize = g_Out.size();
	*ppOut = (uint8_t *)malloc(g_Out.size() + 1);
	if(!g_Out.empty())
		memcpy(*ppOut, g_Out.data(), g_Out.size());
	g_Out.clear();
}

// ---- logs ------------------------------------------------------------------

std::string g_Logs;
bool g_LogOn = false;

class CCaptureLogger : public ILogger
{
public:
	void Log(const CLogMessage *pMessage) override
	{
		if(!g_LogOn)
			return;
		static const char *s_apLevels[] = {"error", "warn", "info", "debug", "trace"};
		g_Logs += s_apLevels[pMessage->m_Level];
		g_Logs += ' ';
		g_Logs += pMessage->m_aSystem;
		g_Logs += ": ";
		g_Logs += pMessage->Message();
		g_Logs += '\n';
	}
};

// ---- windows ---------------------------------------------------------------

struct SWindow
{
	void *m_pGlx;
	int m_Width, m_Height;
};

// ---- storage ---------------------------------------------------------------

std::string g_DataDir;

class CDataStorage : public IStorage
{
public:
	int NumPaths() const override { return 1; }
	void ListDirectory(int, const char *, FS_LISTDIR_CALLBACK, void *) override {}
	void ListDirectoryInfo(int, const char *, FS_LISTDIR_CALLBACK_FILEINFO, void *) override {}
	IOHANDLE OpenFile(const char *pFilename, int Flags, int Type, char *pBuffer, int BufferSize) override
	{
		if(Flags != IOFLAG_READ)
			return nullptr;
		std::string Path = g_DataDir + "/" + pFilename;
		return io_open(Path.c_str(), IOFLAG_READ);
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
	const char *GetBinaryPath(const char *, char *pBuffer, unsigned) override { return pBuffer; }
	const char *GetBinaryPathAbsolute(const char *, char *pBuffer, unsigned) override { return pBuffer; }
};

CDataStorage g_Storage;

// ---- the fragment under test ----------------------------------------------

CCommandProcessorFragment_GLBase *g_pFragment = nullptr;
std::atomic<uint64_t> g_TextureMemory{0}, g_BufferMemory{0}, g_StreamMemory{0}, g_StagingMemory{0};
TTwGraphicsGpuList g_GpuList;
TGLBackendReadPresentedImageData g_ReadPresented;
SWindow *g_pCppWindow = nullptr;
std::vector<std::vector<uint8_t>> g_vFrames;

// ---- command stream reader -------------------------------------------------

struct CReader
{
	const uint8_t *m_p;
	size_t m_n, m_o = 0;
	template<typename T>
	T Get()
	{
		T v;
		memcpy(&v, m_p + m_o, sizeof(T));
		m_o += sizeof(T);
		return v;
	}
	int32_t I() { return Get<int32_t>(); }
	uint32_t U() { return Get<uint32_t>(); }
	uint64_t Q() { return Get<uint64_t>(); }
	float F() { return Get<float>(); }
	bool B() { return Get<uint8_t>() != 0; }
	// malloc'd copy (at least 1 byte)
	void *Blob(size_t *pSize = nullptr)
	{
		size_t n = Q();
		void *p = malloc(n ? n : 1);
		if(n)
			memcpy(p, m_p + m_o, n);
		m_o += n;
		if(pSize)
			*pSize = n;
		return p;
	}
	CCommandBuffer::SState State()
	{
		CCommandBuffer::SState S;
		uint32_t Blend = U();
		S.m_BlendMode = Blend == 0 ? EBlendMode::NONE : Blend == 1 ? EBlendMode::ALPHA : EBlendMode::ADDITIVE;
		S.m_WrapMode = U() == 0 ? EWrapMode::REPEAT : EWrapMode::CLAMP;
		S.m_Texture = I();
		S.m_ScreenTL.x = F();
		S.m_ScreenTL.y = F();
		S.m_ScreenBR.x = F();
		S.m_ScreenBR.y = F();
		S.m_ClipEnable = B();
		S.m_ClipX = I();
		S.m_ClipY = I();
		S.m_ClipW = I();
		S.m_ClipH = I();
		return S;
	}
	ColorRGBA Color()
	{
		float r = F(), g = F(), b = F(), a = F();
		return ColorRGBA(r, g, b, a);
	}
	EPrimitiveType Prim()
	{
		uint32_t p = U();
		return p == 0 ? EPrimitiveType::LINES : p == 1 ? EPrimitiveType::QUADS : EPrimitiveType::TRIANGLES;
	}
	std::vector<SBufferContainerInfo::SAttribute> Attrs()
	{
		std::vector<SBufferContainerInfo::SAttribute> v(Q());
		for(auto &a : v)
		{
			a.m_DataTypeCount = I();
			a.m_Type = U();
			a.m_Normalized = B();
			a.m_pOffset = (void *)(uintptr_t)Q();
			a.m_FuncType = U();
		}
		return v;
	}
};

void Capture(SWindow *pWin, std::vector<uint8_t> &vOut);

// CCommandProcessor_SDL_GL::RunBuffer: the GL fragment first, then the SDL
// fragment's swap/vsync, everything else ignored. Replies are logged.
void RunOne(CReader &R)
{
	using C = CCommandBuffer;
	uint32_t Tag = R.U();
	auto Run = [](const C::SCommand &Cmd) { return g_pFragment->RunCommand(&Cmd) == ERunCommandReturnTypes::RUN_COMMAND_COMMAND_HANDLED; };
	switch(Tag)
	{
	case 1: break; // signal: the general fragment's
	case 2:
	{
		C::SCommand_Texture_Create Cmd;
		Cmd.m_Slot = R.I();
		Cmd.m_Width = R.Q();
		Cmd.m_Height = R.Q();
		Cmd.m_Flags = R.I();
		Cmd.m_pData = (uint8_t *)R.Blob();
		Run(Cmd);
		break;
	}
	case 3:
	{
		C::SCommand_Texture_Destroy Cmd;
		Cmd.m_Slot = R.I();
		Run(Cmd);
		break;
	}
	case 4:
	{
		C::SCommand_TextTextures_Create Cmd;
		Cmd.m_Slot = R.I();
		Cmd.m_SlotOutline = R.I();
		Cmd.m_Width = R.Q();
		Cmd.m_Height = R.Q();
		Cmd.m_pTextData = (uint8_t *)R.Blob();
		Cmd.m_pTextOutlineData = (uint8_t *)R.Blob();
		Run(Cmd);
		break;
	}
	case 5:
	{
		C::SCommand_TextTextures_Destroy Cmd;
		Cmd.m_Slot = R.I();
		Cmd.m_SlotOutline = R.I();
		Run(Cmd);
		break;
	}
	case 6:
	{
		C::SCommand_TextTexture_Update Cmd;
		Cmd.m_Slot = R.I();
		Cmd.m_X = R.I();
		Cmd.m_Y = R.I();
		Cmd.m_Width = R.Q();
		Cmd.m_Height = R.Q();
		Cmd.m_pData = (uint8_t *)R.Blob();
		Run(Cmd);
		break;
	}
	case 7:
	{
		C::SCommand_Clear Cmd;
		Cmd.m_Color = R.Color();
		Cmd.m_ForceClear = R.B();
		Run(Cmd);
		break;
	}
	case 8:
	case 9:
	{
		C::SState State = R.State();
		EPrimitiveType Prim = R.Prim();
		unsigned Count = (unsigned)R.Q();
		void *pVertices = R.Blob();
		if(Tag == 8)
		{
			C::SCommand_Render Cmd;
			Cmd.m_State = State;
			Cmd.m_PrimType = Prim;
			Cmd.m_PrimCount = Count;
			Cmd.m_pVertices = (C::SVertex *)pVertices;
			Run(Cmd);
		}
		else
		{
			C::SCommand_RenderTex3D Cmd;
			Cmd.m_State = State;
			Cmd.m_PrimType = Prim;
			Cmd.m_PrimCount = Count;
			Cmd.m_pVertices = (C::SVertexTex3DStream *)pVertices;
			Run(Cmd);
		}
		free(pVertices);
		break;
	}
	case 10:
	case 11:
	{
		int Index = R.I();
		size_t DataSize = R.Q();
		int Flags = R.I();
		bool Has = R.B();
		void *pData = Has ? R.Blob() : nullptr;
		if(Tag == 10)
		{
			C::SCommand_CreateBufferObject Cmd;
			Cmd.m_BufferIndex = Index;
			Cmd.m_DataSize = DataSize;
			Cmd.m_Flags = Flags;
			Cmd.m_pUploadData = pData;
			Cmd.m_DeletePointer = pData != nullptr;
			Run(Cmd);
		}
		else
		{
			C::SCommand_RecreateBufferObject Cmd;
			Cmd.m_BufferIndex = Index;
			Cmd.m_DataSize = DataSize;
			Cmd.m_Flags = Flags;
			Cmd.m_pUploadData = pData;
			Cmd.m_DeletePointer = pData != nullptr;
			Run(Cmd);
		}
		break;
	}
	case 12:
	{
		C::SCommand_UpdateBufferObject Cmd;
		Cmd.m_BufferIndex = R.I();
		Cmd.m_pOffset = (void *)(uintptr_t)R.Q();
		Cmd.m_pUploadData = R.Blob(&Cmd.m_DataSize);
		Cmd.m_DeletePointer = true;
		Run(Cmd);
		break;
	}
	case 13:
	{
		C::SCommand_CopyBufferObject Cmd;
		Cmd.m_WriteBufferIndex = R.I();
		Cmd.m_ReadBufferIndex = R.I();
		Cmd.m_ReadOffset = R.Q();
		Cmd.m_WriteOffset = R.Q();
		Cmd.m_CopySize = R.Q();
		Run(Cmd);
		break;
	}
	case 14:
	{
		C::SCommand_DeleteBufferObject Cmd;
		Cmd.m_BufferIndex = R.I();
		Run(Cmd);
		break;
	}
	case 15:
	case 16:
	{
		int Index = R.I();
		int Stride = R.I();
		int Binding = R.I();
		std::vector<SBufferContainerInfo::SAttribute> vAttrs = R.Attrs();
		if(Tag == 15)
		{
			C::SCommand_CreateBufferContainer Cmd;
			Cmd.m_BufferContainerIndex = Index;
			Cmd.m_Stride = Stride;
			Cmd.m_VertBufferBindingIndex = Binding;
			Cmd.m_AttrCount = vAttrs.size();
			Cmd.m_pAttributes = vAttrs.data();
			Run(Cmd);
		}
		else
		{
			C::SCommand_UpdateBufferContainer Cmd;
			Cmd.m_BufferContainerIndex = Index;
			Cmd.m_Stride = Stride;
			Cmd.m_VertBufferBindingIndex = Binding;
			Cmd.m_AttrCount = vAttrs.size();
			Cmd.m_pAttributes = vAttrs.data();
			Run(Cmd);
		}
		break;
	}
	case 17:
	{
		C::SCommand_DeleteBufferContainer Cmd;
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_DestroyAllBO = R.B();
		Run(Cmd);
		break;
	}
	case 18:
	{
		C::SCommand_IndicesRequiredNumNotify Cmd;
		Cmd.m_RequiredIndicesNum = R.U();
		Run(Cmd);
		break;
	}
	case 19:
	{
		C::SCommand_RenderTileLayer Cmd;
		Cmd.m_State = R.State();
		Cmd.m_Color = R.Color();
		Cmd.m_IndicesDrawNum = R.I();
		Cmd.m_BufferContainerIndex = R.I();
		size_t n = R.Q();
		std::vector<char *> vOffsets(n + 1);
		std::vector<unsigned> vCounts(n + 1);
		for(size_t i = 0; i < n; i++)
		{
			vOffsets[i] = (char *)(uintptr_t)R.Q();
			vCounts[i] = R.U();
		}
		Cmd.m_pIndicesOffsets = vOffsets.data();
		Cmd.m_pDrawCount = vCounts.data();
		Run(Cmd);
		break;
	}
	case 20:
	{
		C::SCommand_RenderBorderTile Cmd;
		Cmd.m_State = R.State();
		Cmd.m_Color = R.Color();
		Cmd.m_pIndicesOffset = (char *)(uintptr_t)R.Q();
		Cmd.m_DrawNum = R.U();
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_Offset.x = R.F();
		Cmd.m_Offset.y = R.F();
		Cmd.m_Scale.x = R.F();
		Cmd.m_Scale.y = R.F();
		Run(Cmd);
		break;
	}
	case 21:
	{
		bool Grouped = R.B();
		C::SCommand_RenderQuadLayer Cmd(Grouped);
		Cmd.m_State = R.State();
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_QuadNum = R.Q();
		Cmd.m_QuadOffset = R.I();
		Cmd.m_pQuadInfo = (SQuadRenderInfo *)R.Blob();
		Run(Cmd);
		free(Cmd.m_pQuadInfo);
		break;
	}
	case 22:
	{
		C::SCommand_RenderText Cmd;
		Cmd.m_State = R.State();
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_TextureSize = R.I();
		Cmd.m_TextTextureIndex = R.I();
		Cmd.m_TextOutlineTextureIndex = R.I();
		Cmd.m_DrawNum = R.I();
		Cmd.m_TextColor = R.Color();
		Cmd.m_TextOutlineColor = R.Color();
		Run(Cmd);
		break;
	}
	case 23:
	{
		C::SCommand_RenderQuadContainer Cmd;
		Cmd.m_State = R.State();
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_DrawNum = R.U();
		Cmd.m_pOffset = (void *)(uintptr_t)R.Q();
		Run(Cmd);
		break;
	}
	case 24:
	{
		C::SCommand_RenderQuadContainerEx Cmd;
		Cmd.m_State = R.State();
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_Rotation = R.F();
		Cmd.m_Center.x = R.F();
		Cmd.m_Center.y = R.F();
		Cmd.m_VertexColor = R.Color();
		Cmd.m_DrawNum = R.U();
		Cmd.m_pOffset = (void *)(uintptr_t)R.Q();
		Run(Cmd);
		break;
	}
	case 25:
	{
		C::SCommand_RenderQuadContainerAsSpriteMultiple Cmd;
		Cmd.m_State = R.State();
		Cmd.m_BufferContainerIndex = R.I();
		Cmd.m_pRenderInfo = (IGraphics::SRenderSpriteInfo *)R.Blob();
		Cmd.m_Center.x = R.F();
		Cmd.m_Center.y = R.F();
		Cmd.m_VertexColor = R.Color();
		Cmd.m_DrawNum = R.U();
		Cmd.m_DrawCount = R.U();
		Cmd.m_pOffset = (void *)(uintptr_t)R.Q();
		Run(Cmd);
		free(Cmd.m_pRenderInfo);
		break;
	}
	case 26:
	{
		C::SCommand_Swap Cmd;
		if(!Run(Cmd))
		{
			std::vector<uint8_t> vFrame;
			Capture(g_pCppWindow, vFrame);
			g_vFrames.push_back(std::move(vFrame));
			tw_glx_swap(g_pCppWindow->m_pGlx);
		}
		break;
	}
	case 27:
	{
		uint32_t Count = 0;
		bool Ok = false;
		C::SCommand_MultiSampling Cmd;
		Cmd.m_RequestedMultiSamplingCount = R.U();
		Cmd.m_pRetMultiSamplingCount = &Count;
		Cmd.m_pRetOk = &Ok;
		Run(Cmd);
		break;
	}
	case 28:
	{
		bool Ok = false;
		C::SCommand_VSync Cmd;
		Cmd.m_VSync = R.I();
		Cmd.m_pRetOk = &Ok;
		if(!Run(Cmd))
		{
			Ok = cpp_backendgl_swap_interval(g_pCppWindow, Cmd.m_VSync) == 0;
		}
		U32(28);
		U8(Ok);
		break;
	}
	case 29:
	{
		ColorRGBA Color(0, 0, 0, 0);
		bool Swapped = false;
		C::SCommand_TrySwapAndReadPixel Cmd;
		Cmd.m_Position.x = R.I();
		Cmd.m_Position.y = R.I();
		Cmd.m_pColor = &Color;
		Cmd.m_pSwapped = &Swapped;
		Run(Cmd);
		U32(29);
		F32(Color.r);
		F32(Color.g);
		F32(Color.b);
		F32(Color.a);
		U8(Swapped);
		break;
	}
	case 30:
	{
		CImageInfo Image;
		bool Swapped = false;
		C::SCommand_TrySwapAndScreenshot Cmd;
		Cmd.m_pImage = &Image;
		Cmd.m_pSwapped = &Swapped;
		Run(Cmd);
		U32(30);
		U64(Image.m_Width);
		U64(Image.m_Height);
		I32((int)Image.m_Format);
		Blob(Image.m_pData, Image.m_pData ? Image.DataSize() : 0);
		U8(Swapped);
		Image.Free();
		break;
	}
	case 31:
	{
		C::SCommand_Update_Viewport Cmd;
		Cmd.m_X = R.I();
		Cmd.m_Y = R.I();
		Cmd.m_Width = R.I();
		Cmd.m_Height = R.I();
		Cmd.m_DrawableWidth = R.I();
		Cmd.m_DrawableHeight = R.I();
		Cmd.m_ByResize = R.B();
		Run(Cmd);
		break;
	}
	case 32:
	{
		C::SCommand_WindowCreateNtf Cmd;
		Cmd.m_WindowId = R.U();
		Run(Cmd);
		break;
	}
	case 33:
	{
		C::SCommand_WindowDestroyNtf Cmd;
		Cmd.m_WindowId = R.U();
		Run(Cmd);
		break;
	}
	default:
		fprintf(stderr, "backend-gl-parity: unknown tag %u\n", Tag);
		abort();
	}
}

void Capture(SWindow *pWin, std::vector<uint8_t> &vOut)
{
	// the harness reads the back buffer, restoring what it changes
	GLint ReadBuffer, Alignment;
	glGetIntegerv(GL_READ_BUFFER, &ReadBuffer);
	glGetIntegerv(GL_PACK_ALIGNMENT, &Alignment);
	glReadBuffer(GL_BACK);
	glPixelStorei(GL_PACK_ALIGNMENT, 1);
	vOut.resize((size_t)pWin->m_Width * pWin->m_Height * 4);
	glReadPixels(0, 0, pWin->m_Width, pWin->m_Height, GL_RGBA, GL_UNSIGNED_BYTE, vOut.data());
	glPixelStorei(GL_PACK_ALIGNMENT, Alignment);
	glReadBuffer(ReadBuffer);
}

// copied from engine/client/backend_sdl.cpp (needs SDL): the GLEW version
// flags as BackendInitGlew picks them (non-Windows list)
void GlewVersion(int &Major, int &Minor, int &Patch)
{
	Major = Minor = Patch = 0;
	if(GLEW_VERSION_4_6) { Major = 4; Minor = 6; return; }
	if(GLEW_VERSION_4_5) { Major = 4; Minor = 5; return; }
	if(GLEW_VERSION_4_4) { Major = 4; Minor = 4; return; }
	if(GLEW_VERSION_4_3) { Major = 4; Minor = 3; return; }
	if(GLEW_VERSION_4_2) { Major = 4; Minor = 2; return; }
	if(GLEW_VERSION_4_1) { Major = 4; Minor = 1; return; }
	if(GLEW_VERSION_4_0) { Major = 4; Minor = 0; return; }
	if(GLEW_VERSION_3_3) { Major = 3; Minor = 3; return; }
	if(GLEW_VERSION_3_0) { Major = 3; Minor = 0; return; }
	if(GLEW_VERSION_2_1) { Major = 2; Minor = 1; return; }
	if(GLEW_VERSION_2_0) { Major = 2; Minor = 0; return; }
	if(GLEW_VERSION_1_5) { Major = 1; Minor = 5; return; }
	if(GLEW_VERSION_1_4) { Major = 1; Minor = 4; return; }
	if(GLEW_VERSION_1_3) { Major = 1; Minor = 3; return; }
	if(GLEW_VERSION_1_2_1) { Major = 1; Minor = 2; Patch = 1; return; }
	if(GLEW_VERSION_1_2) { Major = 1; Minor = 2; return; }
	if(GLEW_VERSION_1_1) { Major = 1; Minor = 1; return; }
}

} // namespace

extern "C" {

// Opens the X display (once) and installs the log capture.
int cpp_backendgl_open_display(const char *pName)
{
	static bool s_Logger = false;
	if(!tw_glx_open_display(pName))
		return 0;
	if(!s_Logger)
	{
		static CCaptureLogger s_CaptureLogger;
		log_set_global_logger(&s_CaptureLogger);
		s_Logger = true;
	}
	return 1;
}

void cpp_backendgl_set_data_dir(const char *pDir) { g_DataDir = pDir; }

// A mapped X window at (x, y) with a GLX 3.3 core context.
void *cpp_backendgl_window_open(int x, int y, int w, int h)
{
	void *pGlx = tw_glx_window_open(x, y, w, h);
	if(!pGlx)
		return nullptr;
	return new SWindow{pGlx, w, h};
}

void cpp_backendgl_window_close(void *p)
{
	SWindow *pWin = (SWindow *)p;
	tw_glx_window_close(pWin->m_pGlx);
	delete pWin;
}

int cpp_backendgl_make_current(void *p) { return tw_glx_make_current(p ? ((SWindow *)p)->m_pGlx : nullptr); }

void cpp_backendgl_swap(void *p) { tw_glx_swap(((SWindow *)p)->m_pGlx); }

// SDL_GL_SetSwapInterval: 0 on success.
int cpp_backendgl_swap_interval(void *p, int Interval) { return tw_glx_swap_interval(Interval); }

// The back buffer, bottom row first, RGBA (w*h*4 bytes into pOut).
void cpp_backendgl_capture(void *p, uint8_t *pOut)
{
	std::vector<uint8_t> v;
	Capture((SWindow *)p, v);
	memcpy(pOut, v.data(), v.size());
}

// glewInit with the C++ window's context current, then the trace pointer
// swap. Returns the version BackendInitGlew would pick.
int cpp_backendgl_glew_init(int *pVersion)
{
	glewExperimental = GL_TRUE;
	GLenum Result = glewInit();
	if(Result != GLEW_OK)
		return 0;
	GlewVersion(pVersion[0], pVersion[1], pVersion[2]);
	cpp_backendgl_trace_install_glew();
	return 1;
}

void cpp_backendgl_log_enable(int On) { g_LogOn = On != 0; }
void cpp_backendgl_logs_take(uint8_t **ppOut, size_t *pSize)
{
	g_Out.assign(g_Logs.begin(), g_Logs.end());
	g_Logs.clear();
	TakeOut(ppOut, pSize);
}

// A new fragment (`new CCommandProcessorFragment_OpenGL3_3`) for `pWin`.
void cpp_backendgl_fragment_new(void *pWin)
{
	delete g_pFragment;
	g_pFragment = new CCommandProcessorFragment_OpenGL3_3();
	g_pCppWindow = (SWindow *)pWin;
	g_ReadPresented = nullptr;
}

// SCommand_Init. In: backend, requested major/minor/patch, glew
// major/minor/patch, lod bias, driver blocked, dbg_gfx, width, height, then
// 14 capability ints. Out: init error, driver blocked, 14 capability ints,
// has error string; pStrings gets vendor, version, renderer and the error
// string, 256 bytes each.
void cpp_backendgl_fragment_init(const int32_t *pIn, int32_t *pOut, char *pStrings)
{
	g_Config.m_GfxGLMajor = pIn[1];
	g_Config.m_GfxGLMinor = pIn[2];
	g_Config.m_GfxGLPatch = pIn[3];
	g_Config.m_GfxGLTextureLODBIAS = pIn[7];
	g_Config.m_GfxDriverIsBlocked = pIn[8];
	g_Config.m_DbgGfx = pIn[9];

	SBackendCapabilities Caps;
	const int32_t *c = pIn + 12;
	Caps.m_TileBuffering = c[0];
	Caps.m_QuadBuffering = c[1];
	Caps.m_TextBuffering = c[2];
	Caps.m_QuadContainerBuffering = c[3];
	Caps.m_MipMapping = c[4];
	Caps.m_NPOTTextures = c[5];
	Caps.m_3DTextures = c[6];
	Caps.m_2DArrayTextures = c[7];
	Caps.m_2DArrayTexturesAsExtension = c[8];
	Caps.m_ShaderSupport = c[9];
	Caps.m_TrianglesAsQuads = c[10];
	Caps.m_ContextMajor = c[11];
	Caps.m_ContextMinor = c[12];
	Caps.m_ContextPatch = c[13];

	int InitError = 0;
	const char *pErrorStr = nullptr;
	CCommandProcessorFragment_GLBase::SCommand_Init Cmd;
	Cmd.m_pWindow = nullptr;
	Cmd.m_Width = pIn[10];
	Cmd.m_Height = pIn[11];
	Cmd.m_pStorage = &g_Storage;
	Cmd.m_pTextureMemoryUsage = &g_TextureMemory;
	Cmd.m_pBufferMemoryUsage = &g_BufferMemory;
	Cmd.m_pStreamMemoryUsage = &g_StreamMemory;
	Cmd.m_pStagingMemoryUsage = &g_StagingMemory;
	Cmd.m_pGpuList = &g_GpuList;
	Cmd.m_pReadPresentedImageDataFunc = &g_ReadPresented;
	Cmd.m_pCapabilities = &Caps;
	Cmd.m_pInitError = &InitError;
	Cmd.m_pErrStringPtr = &pErrorStr;
	Cmd.m_pVendorString = pStrings;
	Cmd.m_pVersionString = pStrings + 256;
	Cmd.m_pRendererString = pStrings + 512;
	Cmd.m_RequestedMajor = pIn[1];
	Cmd.m_RequestedMinor = pIn[2];
	Cmd.m_RequestedPatch = pIn[3];
	Cmd.m_RequestedBackend = pIn[0] == 0 ? BACKEND_TYPE_OPENGL : BACKEND_TYPE_OPENGL_ES;
	Cmd.m_GlewMajor = pIn[4];
	Cmd.m_GlewMinor = pIn[5];
	Cmd.m_GlewPatch = pIn[6];
	g_pFragment->RunCommand(&Cmd);

	pOut[0] = InitError;
	pOut[1] = g_Config.m_GfxDriverIsBlocked;
	int32_t *o = pOut + 2;
	o[0] = Caps.m_TileBuffering;
	o[1] = Caps.m_QuadBuffering;
	o[2] = Caps.m_TextBuffering;
	o[3] = Caps.m_QuadContainerBuffering;
	o[4] = Caps.m_MipMapping;
	o[5] = Caps.m_NPOTTextures;
	o[6] = Caps.m_3DTextures;
	o[7] = Caps.m_2DArrayTextures;
	o[8] = Caps.m_2DArrayTexturesAsExtension;
	o[9] = Caps.m_ShaderSupport;
	o[10] = Caps.m_TrianglesAsQuads;
	o[11] = Caps.m_ContextMajor;
	o[12] = Caps.m_ContextMinor;
	o[13] = Caps.m_ContextPatch;
	pOut[16] = pErrorStr != nullptr;
	if(pErrorStr)
		str_copy(pStrings + 768, pErrorStr, 256);
}

void cpp_backendgl_fragment_shutdown()
{
	CCommandProcessorFragment_GLBase::SCommand_Shutdown Cmd;
	g_pFragment->RunCommand(&Cmd);
}

void cpp_backendgl_fragment_delete()
{
	delete g_pFragment;
	g_pFragment = nullptr;
}

// Runs serialized commands; the replies (vsync, read pixel, screenshot) are
// returned in order.
void cpp_backendgl_fragment_run(const uint8_t *pData, size_t Size, uint8_t **ppReply, size_t *pReplySize)
{
	g_Out.clear();
	CReader R{pData, Size};
	while(R.m_o < R.m_n)
		RunOne(R);
	TakeOut(ppReply, pReplySize);
}

uint64_t cpp_backendgl_fragment_texture_memory() { return g_TextureMemory.load(); }

// m_pReadPresentedImageDataFunc: width, height, format, data.
int cpp_backendgl_fragment_presented(uint8_t **ppOut, size_t *pSize)
{
	g_Out.clear();
	if(!g_ReadPresented)
		return -1;
	uint32_t w = 0, h = 0;
	CImageInfo::EImageFormat Format = CImageInfo::FORMAT_UNDEFINED;
	std::vector<uint8_t> vData;
	bool Ok = g_ReadPresented(w, h, Format, vData);
	U8(Ok);
	U32(w);
	U32(h);
	I32((int)Format);
	Blob(vData.data(), vData.size());
	TakeOut(ppOut, pSize);
	return 0;
}

// The frames the SDL-fragment substitute captured at each swap, as
// concatenated w*h*4 images.
void cpp_backendgl_frames_take(uint8_t **ppOut, size_t *pSize, size_t *pCount)
{
	g_Out.clear();
	for(const auto &f : g_vFrames)
		Put(f.data(), f.size());
	*pCount = g_vFrames.size();
	g_vFrames.clear();
	TakeOut(ppOut, pSize);
}

// CGLSLCompiler::ParseLine.
void cpp_backendgl_parse_line(const int32_t *pCfg, const char *pLine, uint8_t **ppOut, size_t *pSize)
{
	CGLSLCompiler Compiler(pCfg[0], pCfg[1], pCfg[2], pCfg[3] != 0, pCfg[4] / 1000.0f);
	Compiler.SetHasTextureArray(pCfg[5] != 0);
	Compiler.SetTextureReplaceType((CGLSLCompiler::ETextureReplaceType)pCfg[6]);
	std::string Line;
	Compiler.ParseLine(Line, pLine, pCfg[7] ? CGLSLCompiler::EShaderType::FRAGMENT : CGLSLCompiler::EShaderType::VERTEX);
	g_Out.assign(Line.begin(), Line.end());
	TakeOut(ppOut, pSize);
}

// CGLSL::LoadShader with a compiler configured like cpp_backendgl_parse_line
// plus `pDefines` ("name=value\n" lines); the source reaches the trace's
// shader source list. Returns whether it compiled.
int cpp_backendgl_load_shader(const int32_t *pCfg, const char *pDefines, const char *pFile)
{
	CGLSLCompiler Compiler(pCfg[0], pCfg[1], pCfg[2], pCfg[3] != 0, pCfg[4] / 1000.0f);
	Compiler.SetHasTextureArray(pCfg[5] != 0);
	Compiler.SetTextureReplaceType((CGLSLCompiler::ETextureReplaceType)pCfg[6]);
	std::string Defines = pDefines;
	size_t Pos = 0;
	while(Pos < Defines.size())
	{
		size_t End = Defines.find('\n', Pos);
		std::string Line = Defines.substr(Pos, End - Pos);
		size_t Eq = Line.find('=');
		Compiler.AddDefine(Line.substr(0, Eq).c_str(), Line.substr(Eq + 1).c_str());
		Pos = End + 1;
	}
	CGLSL Shader;
	return Shader.LoadShader(&Compiler, &g_Storage, pFile, pCfg[7] ? GL_FRAGMENT_SHADER : GL_VERTEX_SHADER);
}

// ParseBlocklistDriverVersions: -1 if not blocked, else the reason index 0
// and the allowed version.
int cpp_backendgl_blocklist(const char *pVendor, const char *pVersion, int32_t *pOut)
{
	int Major = -1, Minor = -1, Patch = -1;
	bool Warn = false;
	const char *pReason = ParseBlocklistDriverVersions(pVendor, pVersion, Major, Minor, Patch, Warn);
	pOut[0] = Major;
	pOut[1] = Minor;
	pOut[2] = Patch;
	pOut[3] = Warn;
	return pReason ? 0 : -1;
}

} // extern "C"
