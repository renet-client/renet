// OpenGL call tracing shared by both sides of the differential test.
//
// Every GL entry point the GL 3.3 backend (C++ or Rust/glow) uses is wrapped:
// the wrapper appends one normalized line to the trace while tracing is on,
// then calls the driver. The C++ backend reaches the wrappers through the
// redirect of gl_redirect.h (GL 1.1) and through GLEW's function pointers,
// which are swapped after glewInit; the Rust side gets them from glow's
// loader (cpp_backendgl_get_proc).
//
// Normalizations (calls that differ only in form between the two sides):
// - glGen*/glDelete* are logged one line per name, deleting name 0 is not
//   logged (GL ignores it; the C++ passes stale zero names, glow cannot);
// - glUniform* to location -1 and glSamplerParameter* on sampler 0 are not
//   logged (no-ops / errors without effect, glow skips them);
// - glGetAttachedShaders and glGetProgramiv(GL_ATTACHED_SHADERS) are not
//   logged (glow has no wrapper for them, the Rust side tracks attachments);
// - glGetString is not logged: the Rust backend reads GL_VERSION once more
//   for GLEW's version detection (GLEW reads it untraced on the C++ side),
//   and what the strings lead to is compared through the init results;
// - glShaderSource is logged as the hash of the concatenated source, which
//   is also kept whole for a direct comparison.
#define TW_NO_GL_REDIRECT
#include "gl_redirect.h"

#include <GL/glxew.h>

#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace {

bool g_On = false;
std::string g_Trace;
std::vector<std::string> g_vSources;

bool g_FakeStrings = false;
std::string g_FakeVendor, g_FakeVersion, g_FakeRenderer;

void Log(const char *pFmt, ...)
{
	char aBuf[512];
	va_list Args;
	va_start(Args, pFmt);
	vsnprintf(aBuf, sizeof(aBuf), pFmt, Args);
	va_end(Args);
	g_Trace += aBuf;
	g_Trace += '\n';
}

uint64_t Hash(const void *pData, size_t Size)
{
	uint64_t h = 1469598103934665603ull;
	const uint8_t *p = (const uint8_t *)pData;
	for(size_t i = 0; i < Size; i++)
	{
		h ^= p[i];
		h *= 1099511628211ull;
	}
	return h;
}

uint32_t Bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, 4);
	return u;
}

int Channels(GLenum Format)
{
	switch(Format)
	{
	case GL_RGBA: return 4;
	case GL_RGB: return 3;
	case GL_RG: return 2;
	case GL_RED:
	case GL_ALPHA: return 1;
	default: return 4;
	}
}

// bytes GL reads/writes for an image of w*h*d pixels at the current
// (un)pack alignment
size_t ImageBytes(GLenum AlignmentParam, GLsizei w, GLsizei h, GLsizei d, GLenum Format, GLenum Type)
{
	if(w <= 0 || h <= 0 || d <= 0)
		return 0;
	GLint Alignment = 4;
	glGetIntegerv(AlignmentParam, &Alignment);
	size_t TypeSize = Type == GL_FLOAT ? 4 : 1;
	size_t Row = (size_t)w * Channels(Format) * TypeSize;
	size_t Aligned = (Row + Alignment - 1) / Alignment * Alignment;
	return Aligned * ((size_t)h * d - 1) + Row;
}

void LogData(const char *pName, const void *pData, size_t Size)
{
	if(pData)
		Log("  %s %zu %016llx", pName, Size, (unsigned long long)Hash(pData, Size));
	else
		Log("  %s null", pName);
}

void *Real(const char *pName)
{
	void *p = (void *)glXGetProcAddressARB((const GLubyte *)pName);
	if(!p)
	{
		fprintf(stderr, "backend-gl-parity: missing GL function %s\n", pName);
		abort();
	}
	return p;
}

} // namespace

// ---- GL 1.1 ----------------------------------------------------------------

extern "C" {

void GLAPIENTRY tw_trace_glViewport(GLint x, GLint y, GLsizei w, GLsizei h)
{
	if(g_On)
		Log("glViewport %d %d %d %d", x, y, w, h);
	glViewport(x, y, w, h);
}
void GLAPIENTRY tw_trace_glEnable(GLenum a)
{
	if(g_On)
		Log("glEnable %x", a);
	glEnable(a);
}
void GLAPIENTRY tw_trace_glDisable(GLenum a)
{
	if(g_On)
		Log("glDisable %x", a);
	glDisable(a);
}
void GLAPIENTRY tw_trace_glBlendFunc(GLenum a, GLenum b)
{
	if(g_On)
		Log("glBlendFunc %x %x", a, b);
	glBlendFunc(a, b);
}
void GLAPIENTRY tw_trace_glScissor(GLint x, GLint y, GLsizei w, GLsizei h)
{
	if(g_On)
		Log("glScissor %d %d %d %d", x, y, w, h);
	glScissor(x, y, w, h);
}
void GLAPIENTRY tw_trace_glBindTexture(GLenum a, GLuint b)
{
	if(g_On)
		Log("glBindTexture %x %u", a, b);
	glBindTexture(a, b);
}
void GLAPIENTRY tw_trace_glTexParameteri(GLenum a, GLenum b, GLint c)
{
	if(g_On)
		Log("glTexParameteri %x %x %d", a, b, c);
	glTexParameteri(a, b, c);
}
void GLAPIENTRY tw_trace_glTexParameterf(GLenum a, GLenum b, GLfloat c)
{
	if(g_On)
		Log("glTexParameterf %x %x %08x", a, b, Bits(c));
	glTexParameterf(a, b, c);
}
void GLAPIENTRY tw_trace_glTexImage2D(GLenum Target, GLint Level, GLint IFmt, GLsizei w, GLsizei h, GLint Border, GLenum Fmt, GLenum Type, const void *pData)
{
	if(g_On)
	{
		Log("glTexImage2D %x %d %x %d %d %d %x %x", Target, Level, IFmt, w, h, Border, Fmt, Type);
		LogData("pixels", pData, ImageBytes(GL_UNPACK_ALIGNMENT, w, h, 1, Fmt, Type));
	}
	glTexImage2D(Target, Level, IFmt, w, h, Border, Fmt, Type, pData);
}
void GLAPIENTRY tw_trace_glTexSubImage2D(GLenum Target, GLint Level, GLint x, GLint y, GLsizei w, GLsizei h, GLenum Fmt, GLenum Type, const void *pData)
{
	if(g_On)
	{
		Log("glTexSubImage2D %x %d %d %d %d %d %x %x", Target, Level, x, y, w, h, Fmt, Type);
		LogData("pixels", pData, ImageBytes(GL_UNPACK_ALIGNMENT, w, h, 1, Fmt, Type));
	}
	glTexSubImage2D(Target, Level, x, y, w, h, Fmt, Type, pData);
}
void GLAPIENTRY tw_trace_glGenTextures(GLsizei n, GLuint *p)
{
	glGenTextures(n, p);
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			Log("glGenTextures %u", p[i]);
}
void GLAPIENTRY tw_trace_glDeleteTextures(GLsizei n, const GLuint *p)
{
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			if(p[i])
				Log("glDeleteTextures %u", p[i]);
	glDeleteTextures(n, p);
}
void GLAPIENTRY tw_trace_glClearColor(GLfloat r, GLfloat g, GLfloat b, GLfloat a)
{
	if(g_On)
		Log("glClearColor %08x %08x %08x %08x", Bits(r), Bits(g), Bits(b), Bits(a));
	glClearColor(r, g, b, a);
}
void GLAPIENTRY tw_trace_glClear(GLbitfield m)
{
	if(g_On)
		Log("glClear %x", m);
	glClear(m);
}
void GLAPIENTRY tw_trace_glReadBuffer(GLenum a)
{
	if(g_On)
		Log("glReadBuffer %x", a);
	glReadBuffer(a);
}
void GLAPIENTRY tw_trace_glGetIntegerv(GLenum Name, GLint *p)
{
	glGetIntegerv(Name, p);
	if(g_On)
	{
		if(Name == GL_VIEWPORT || Name == GL_SCISSOR_BOX)
			Log("glGetIntegerv %x %d %d %d %d", Name, p[0], p[1], p[2], p[3]);
		else
			Log("glGetIntegerv %x %d", Name, p[0]);
	}
}
void GLAPIENTRY tw_trace_glPixelStorei(GLenum a, GLint b)
{
	if(g_On)
		Log("glPixelStorei %x %d", a, b);
	glPixelStorei(a, b);
}
void GLAPIENTRY tw_trace_glReadPixels(GLint x, GLint y, GLsizei w, GLsizei h, GLenum Fmt, GLenum Type, void *pData)
{
	glReadPixels(x, y, w, h, Fmt, Type, pData);
	if(g_On)
	{
		Log("glReadPixels %d %d %d %d %x %x", x, y, w, h, Fmt, Type);
		LogData("pixels", pData, ImageBytes(GL_PACK_ALIGNMENT, w, h, 1, Fmt, Type));
	}
}
void GLAPIENTRY tw_trace_glDrawArrays(GLenum m, GLint f, GLsizei c)
{
	if(g_On)
		Log("glDrawArrays %x %d %d", m, f, c);
	glDrawArrays(m, f, c);
}
void GLAPIENTRY tw_trace_glDrawElements(GLenum m, GLsizei c, GLenum t, const void *o)
{
	if(g_On)
		Log("glDrawElements %x %d %x %zx", m, c, t, (size_t)(uintptr_t)o);
	glDrawElements(m, c, t, o);
}
const GLubyte *GLAPIENTRY tw_trace_glGetString(GLenum Name)
{
	if(g_FakeStrings)
	{
		if(Name == GL_VENDOR)
			return (const GLubyte *)g_FakeVendor.c_str();
		if(Name == GL_VERSION)
			return (const GLubyte *)g_FakeVersion.c_str();
		if(Name == GL_RENDERER)
			return (const GLubyte *)g_FakeRenderer.c_str();
	}
	return glGetString(Name);
}
void GLAPIENTRY tw_trace_glDepthMask(GLboolean a)
{
	if(g_On)
		Log("glDepthMask %d", a);
	glDepthMask(a);
}

} // extern "C"

// ---- through pointers ------------------------------------------------------

#define TW_PTR_FUNCS(X) \
	X(ActiveTexture, PFNGLACTIVETEXTUREPROC) \
	X(BindSampler, PFNGLBINDSAMPLERPROC) \
	X(GenSamplers, PFNGLGENSAMPLERSPROC) \
	X(DeleteSamplers, PFNGLDELETESAMPLERSPROC) \
	X(SamplerParameteri, PFNGLSAMPLERPARAMETERIPROC) \
	X(SamplerParameterf, PFNGLSAMPLERPARAMETERFPROC) \
	X(GenerateMipmap, PFNGLGENERATEMIPMAPPROC) \
	X(TexImage3D, PFNGLTEXIMAGE3DPROC) \
	X(UseProgram, PFNGLUSEPROGRAMPROC) \
	X(UniformMatrix4x2fv, PFNGLUNIFORMMATRIX4X2FVPROC) \
	X(Uniform4fv, PFNGLUNIFORM4FVPROC) \
	X(Uniform2fv, PFNGLUNIFORM2FVPROC) \
	X(Uniform1fv, PFNGLUNIFORM1FVPROC) \
	X(Uniform1i, PFNGLUNIFORM1IPROC) \
	X(Uniform1f, PFNGLUNIFORM1FPROC) \
	X(GetUniformLocation, PFNGLGETUNIFORMLOCATIONPROC) \
	X(CreateProgram, PFNGLCREATEPROGRAMPROC) \
	X(DeleteProgram, PFNGLDELETEPROGRAMPROC) \
	X(AttachShader, PFNGLATTACHSHADERPROC) \
	X(DetachShader, PFNGLDETACHSHADERPROC) \
	X(LinkProgram, PFNGLLINKPROGRAMPROC) \
	X(GetProgramiv, PFNGLGETPROGRAMIVPROC) \
	X(GetProgramInfoLog, PFNGLGETPROGRAMINFOLOGPROC) \
	X(GetAttachedShaders, PFNGLGETATTACHEDSHADERSPROC) \
	X(CreateShader, PFNGLCREATESHADERPROC) \
	X(ShaderSource, PFNGLSHADERSOURCEPROC) \
	X(CompileShader, PFNGLCOMPILESHADERPROC) \
	X(GetShaderiv, PFNGLGETSHADERIVPROC) \
	X(GetShaderInfoLog, PFNGLGETSHADERINFOLOGPROC) \
	X(DeleteShader, PFNGLDELETESHADERPROC) \
	X(GenBuffers, PFNGLGENBUFFERSPROC) \
	X(DeleteBuffers, PFNGLDELETEBUFFERSPROC) \
	X(BindBuffer, PFNGLBINDBUFFERPROC) \
	X(BufferData, PFNGLBUFFERDATAPROC) \
	X(BufferSubData, PFNGLBUFFERSUBDATAPROC) \
	X(CopyBufferSubData, PFNGLCOPYBUFFERSUBDATAPROC) \
	X(GenVertexArrays, PFNGLGENVERTEXARRAYSPROC) \
	X(DeleteVertexArrays, PFNGLDELETEVERTEXARRAYSPROC) \
	X(BindVertexArray, PFNGLBINDVERTEXARRAYPROC) \
	X(EnableVertexAttribArray, PFNGLENABLEVERTEXATTRIBARRAYPROC) \
	X(DisableVertexAttribArray, PFNGLDISABLEVERTEXATTRIBARRAYPROC) \
	X(VertexAttribPointer, PFNGLVERTEXATTRIBPOINTERPROC) \
	X(VertexAttribIPointer, PFNGLVERTEXATTRIBIPOINTERPROC) \
	X(DrawElementsInstanced, PFNGLDRAWELEMENTSINSTANCEDPROC) \
	X(DebugMessageCallback, PFNGLDEBUGMESSAGECALLBACKPROC)

namespace {
#define TW_REAL(Name, Type) Type r_gl##Name = nullptr;
TW_PTR_FUNCS(TW_REAL)
#undef TW_REAL
} // namespace

extern "C" {

void GLAPIENTRY tw_trace_glActiveTexture(GLenum a)
{
	if(g_On)
		Log("glActiveTexture %x", a);
	r_glActiveTexture(a);
}
void GLAPIENTRY tw_trace_glBindSampler(GLuint u, GLuint s)
{
	if(g_On)
		Log("glBindSampler %u %u", u, s);
	r_glBindSampler(u, s);
}
void GLAPIENTRY tw_trace_glGenSamplers(GLsizei n, GLuint *p)
{
	r_glGenSamplers(n, p);
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			Log("glGenSamplers %u", p[i]);
}
void GLAPIENTRY tw_trace_glDeleteSamplers(GLsizei n, const GLuint *p)
{
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			if(p[i])
				Log("glDeleteSamplers %u", p[i]);
	r_glDeleteSamplers(n, p);
}
void GLAPIENTRY tw_trace_glSamplerParameteri(GLuint s, GLenum n, GLint v)
{
	if(g_On && s)
		Log("glSamplerParameteri %u %x %d", s, n, v);
	r_glSamplerParameteri(s, n, v);
}
void GLAPIENTRY tw_trace_glSamplerParameterf(GLuint s, GLenum n, GLfloat v)
{
	if(g_On && s)
		Log("glSamplerParameterf %u %x %08x", s, n, Bits(v));
	r_glSamplerParameterf(s, n, v);
}
void GLAPIENTRY tw_trace_glGenerateMipmap(GLenum t)
{
	if(g_On)
		Log("glGenerateMipmap %x", t);
	r_glGenerateMipmap(t);
}
void GLAPIENTRY tw_trace_glTexImage3D(GLenum Target, GLint Level, GLint IFmt, GLsizei w, GLsizei h, GLsizei d, GLint Border, GLenum Fmt, GLenum Type, const void *pData)
{
	if(g_On)
	{
		Log("glTexImage3D %x %d %x %d %d %d %d %x %x", Target, Level, IFmt, w, h, d, Border, Fmt, Type);
		LogData("pixels", pData, ImageBytes(GL_UNPACK_ALIGNMENT, w, h, d, Fmt, Type));
	}
	r_glTexImage3D(Target, Level, IFmt, w, h, d, Border, Fmt, Type, pData);
}
void GLAPIENTRY tw_trace_glUseProgram(GLuint p)
{
	if(g_On)
		Log("glUseProgram %u", p);
	r_glUseProgram(p);
}
void GLAPIENTRY tw_trace_glUniformMatrix4x2fv(GLint l, GLsizei c, GLboolean t, const GLfloat *v)
{
	if(g_On && l != -1)
	{
		Log("glUniformMatrix4x2fv %d %d %d", l, c, t);
		LogData("values", v, (size_t)c * 8 * 4);
	}
	r_glUniformMatrix4x2fv(l, c, t, v);
}
void GLAPIENTRY tw_trace_glUniform4fv(GLint l, GLsizei c, const GLfloat *v)
{
	if(g_On && l != -1)
	{
		Log("glUniform4fv %d %d", l, c);
		LogData("values", v, (size_t)c * 4 * 4);
	}
	r_glUniform4fv(l, c, v);
}
void GLAPIENTRY tw_trace_glUniform2fv(GLint l, GLsizei c, const GLfloat *v)
{
	if(g_On && l != -1)
	{
		Log("glUniform2fv %d %d", l, c);
		LogData("values", v, (size_t)c * 2 * 4);
	}
	r_glUniform2fv(l, c, v);
}
void GLAPIENTRY tw_trace_glUniform1fv(GLint l, GLsizei c, const GLfloat *v)
{
	if(g_On && l != -1)
	{
		Log("glUniform1fv %d %d", l, c);
		LogData("values", v, (size_t)c * 4);
	}
	r_glUniform1fv(l, c, v);
}
void GLAPIENTRY tw_trace_glUniform1i(GLint l, GLint v)
{
	if(g_On && l != -1)
		Log("glUniform1i %d %d", l, v);
	r_glUniform1i(l, v);
}
void GLAPIENTRY tw_trace_glUniform1f(GLint l, GLfloat v)
{
	if(g_On && l != -1)
		Log("glUniform1f %d %08x", l, Bits(v));
	r_glUniform1f(l, v);
}
GLint GLAPIENTRY tw_trace_glGetUniformLocation(GLuint p, const GLchar *n)
{
	GLint r = r_glGetUniformLocation(p, n);
	if(g_On)
		Log("glGetUniformLocation %u %s %d", p, n, r);
	return r;
}
GLuint GLAPIENTRY tw_trace_glCreateProgram()
{
	GLuint r = r_glCreateProgram();
	if(g_On)
		Log("glCreateProgram %u", r);
	return r;
}
void GLAPIENTRY tw_trace_glDeleteProgram(GLuint p)
{
	if(g_On)
		Log("glDeleteProgram %u", p);
	r_glDeleteProgram(p);
}
void GLAPIENTRY tw_trace_glAttachShader(GLuint p, GLuint s)
{
	if(g_On)
		Log("glAttachShader %u %u", p, s);
	r_glAttachShader(p, s);
}
void GLAPIENTRY tw_trace_glDetachShader(GLuint p, GLuint s)
{
	if(g_On)
		Log("glDetachShader %u %u", p, s);
	r_glDetachShader(p, s);
}
void GLAPIENTRY tw_trace_glLinkProgram(GLuint p)
{
	if(g_On)
		Log("glLinkProgram %u", p);
	r_glLinkProgram(p);
}
void GLAPIENTRY tw_trace_glGetProgramiv(GLuint p, GLenum n, GLint *v)
{
	r_glGetProgramiv(p, n, v);
	if(g_On && n != GL_ATTACHED_SHADERS)
		Log("glGetProgramiv %u %x %d", p, n, *v);
}
void GLAPIENTRY tw_trace_glGetProgramInfoLog(GLuint p, GLsizei Max, GLsizei *pLen, GLchar *pLog)
{
	r_glGetProgramInfoLog(p, Max, pLen, pLog);
	if(g_On)
		Log("glGetProgramInfoLog %u %016llx", p, (unsigned long long)Hash(pLog, strnlen(pLog, Max)));
}
void GLAPIENTRY tw_trace_glGetAttachedShaders(GLuint p, GLsizei Max, GLsizei *pCount, GLuint *pShaders)
{
	r_glGetAttachedShaders(p, Max, pCount, pShaders);
}
GLuint GLAPIENTRY tw_trace_glCreateShader(GLenum t)
{
	GLuint r = r_glCreateShader(t);
	if(g_On)
		Log("glCreateShader %x %u", t, r);
	return r;
}
void GLAPIENTRY tw_trace_glShaderSource(GLuint s, GLsizei n, const GLchar *const *ppStr, const GLint *pLen)
{
	if(g_On)
	{
		std::string Source;
		for(GLsizei i = 0; i < n; i++)
		{
			if(pLen && pLen[i] >= 0)
				Source.append(ppStr[i], pLen[i]);
			else
				Source.append(ppStr[i]);
		}
		Log("glShaderSource %u %zu %016llx", s, Source.size(), (unsigned long long)Hash(Source.data(), Source.size()));
		g_vSources.push_back(Source);
	}
	r_glShaderSource(s, n, ppStr, pLen);
}
void GLAPIENTRY tw_trace_glCompileShader(GLuint s)
{
	if(g_On)
		Log("glCompileShader %u", s);
	r_glCompileShader(s);
}
void GLAPIENTRY tw_trace_glGetShaderiv(GLuint s, GLenum n, GLint *v)
{
	r_glGetShaderiv(s, n, v);
	if(g_On)
		Log("glGetShaderiv %u %x %d", s, n, *v);
}
void GLAPIENTRY tw_trace_glGetShaderInfoLog(GLuint s, GLsizei Max, GLsizei *pLen, GLchar *pLog)
{
	r_glGetShaderInfoLog(s, Max, pLen, pLog);
	if(g_On)
		Log("glGetShaderInfoLog %u %016llx", s, (unsigned long long)Hash(pLog, strnlen(pLog, Max)));
}
void GLAPIENTRY tw_trace_glDeleteShader(GLuint s)
{
	if(g_On)
		Log("glDeleteShader %u", s);
	r_glDeleteShader(s);
}
void GLAPIENTRY tw_trace_glGenBuffers(GLsizei n, GLuint *p)
{
	r_glGenBuffers(n, p);
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			Log("glGenBuffers %u", p[i]);
}
void GLAPIENTRY tw_trace_glDeleteBuffers(GLsizei n, const GLuint *p)
{
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			if(p[i])
				Log("glDeleteBuffers %u", p[i]);
	r_glDeleteBuffers(n, p);
}
void GLAPIENTRY tw_trace_glBindBuffer(GLenum t, GLuint b)
{
	if(g_On)
		Log("glBindBuffer %x %u", t, b);
	r_glBindBuffer(t, b);
}
void GLAPIENTRY tw_trace_glBufferData(GLenum t, GLsizeiptr Size, const void *pData, GLenum Usage)
{
	if(g_On)
	{
		Log("glBufferData %x %zd %x", t, (ptrdiff_t)Size, Usage);
		LogData("data", pData, (size_t)Size);
	}
	r_glBufferData(t, Size, pData, Usage);
}
void GLAPIENTRY tw_trace_glBufferSubData(GLenum t, GLintptr Offset, GLsizeiptr Size, const void *pData)
{
	if(g_On)
	{
		Log("glBufferSubData %x %zd %zd", t, (ptrdiff_t)Offset, (ptrdiff_t)Size);
		LogData("data", pData, (size_t)Size);
	}
	r_glBufferSubData(t, Offset, Size, pData);
}
void GLAPIENTRY tw_trace_glCopyBufferSubData(GLenum r, GLenum w, GLintptr ro, GLintptr wo, GLsizeiptr s)
{
	if(g_On)
		Log("glCopyBufferSubData %x %x %zd %zd %zd", r, w, (ptrdiff_t)ro, (ptrdiff_t)wo, (ptrdiff_t)s);
	r_glCopyBufferSubData(r, w, ro, wo, s);
}
void GLAPIENTRY tw_trace_glGenVertexArrays(GLsizei n, GLuint *p)
{
	r_glGenVertexArrays(n, p);
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			Log("glGenVertexArrays %u", p[i]);
}
void GLAPIENTRY tw_trace_glDeleteVertexArrays(GLsizei n, const GLuint *p)
{
	if(g_On)
		for(GLsizei i = 0; i < n; i++)
			if(p[i])
				Log("glDeleteVertexArrays %u", p[i]);
	r_glDeleteVertexArrays(n, p);
}
void GLAPIENTRY tw_trace_glBindVertexArray(GLuint a)
{
	if(g_On)
		Log("glBindVertexArray %u", a);
	r_glBindVertexArray(a);
}
void GLAPIENTRY tw_trace_glEnableVertexAttribArray(GLuint i)
{
	if(g_On)
		Log("glEnableVertexAttribArray %u", i);
	r_glEnableVertexAttribArray(i);
}
void GLAPIENTRY tw_trace_glDisableVertexAttribArray(GLuint i)
{
	if(g_On)
		Log("glDisableVertexAttribArray %u", i);
	r_glDisableVertexAttribArray(i);
}
void GLAPIENTRY tw_trace_glVertexAttribPointer(GLuint i, GLint s, GLenum t, GLboolean n, GLsizei st, const void *o)
{
	if(g_On)
		Log("glVertexAttribPointer %u %d %x %d %d %zx", i, s, t, n, st, (size_t)(uintptr_t)o);
	r_glVertexAttribPointer(i, s, t, n, st, o);
}
void GLAPIENTRY tw_trace_glVertexAttribIPointer(GLuint i, GLint s, GLenum t, GLsizei st, const void *o)
{
	if(g_On)
		Log("glVertexAttribIPointer %u %d %x %d %zx", i, s, t, st, (size_t)(uintptr_t)o);
	r_glVertexAttribIPointer(i, s, t, st, o);
}
void GLAPIENTRY tw_trace_glDrawElementsInstanced(GLenum m, GLsizei c, GLenum t, const void *o, GLsizei n)
{
	if(g_On)
		Log("glDrawElementsInstanced %x %d %x %zx %d", m, c, t, (size_t)(uintptr_t)o, n);
	r_glDrawElementsInstanced(m, c, t, o, n);
}
void GLAPIENTRY tw_trace_glDebugMessageCallback(GLDEBUGPROC f, const void *p)
{
	if(g_On)
		Log("glDebugMessageCallback");
	r_glDebugMessageCallback(f, p);
}

// ---- control ---------------------------------------------------------------

void cpp_backendgl_trace_load_real()
{
	static bool s_Loaded = false;
	if(s_Loaded)
		return;
	s_Loaded = true;
#define TW_LOAD(Name, Type) r_gl##Name = (Type)Real("gl" #Name);
	TW_PTR_FUNCS(TW_LOAD)
#undef TW_LOAD
}

// Points GLEW's function pointers at the wrappers (after glewInit).
void cpp_backendgl_trace_install_glew()
{
	cpp_backendgl_trace_load_real();
#define TW_SWAP(Name, Type) __glew##Name = tw_trace_gl##Name;
	TW_PTR_FUNCS(TW_SWAP)
#undef TW_SWAP
}

// glow's loader: a wrapper where there is one, the driver's entry point
// otherwise.
void *cpp_backendgl_get_proc(const char *pName)
{
	cpp_backendgl_trace_load_real();
	static std::map<std::string, void *> s_Wrappers = [] {
		std::map<std::string, void *> m;
#define TW_ADD11(Ret, Name, Params, Args) m[#Name] = (void *)&tw_trace_##Name;
		TW_GL11_FUNCS(TW_ADD11)
#undef TW_ADD11
#define TW_ADD(Name, Type) m["gl" #Name] = (void *)&tw_trace_gl##Name;
		TW_PTR_FUNCS(TW_ADD)
#undef TW_ADD
		return m;
	}();
	auto It = s_Wrappers.find(pName);
	if(It != s_Wrappers.end())
		return It->second;
	return (void *)glXGetProcAddressARB((const GLubyte *)pName);
}

void cpp_backendgl_trace_enable(int On) { g_On = On != 0; }

// Moves the trace text out (malloc'd, `*pSize` bytes).
void cpp_backendgl_trace_take(char **ppOut, size_t *pSize)
{
	*pSize = g_Trace.size();
	*ppOut = (char *)malloc(g_Trace.size() + 1);
	memcpy(*ppOut, g_Trace.data(), g_Trace.size());
	g_Trace.clear();
}

// Moves the recorded shader sources out, each followed by a NUL.
void cpp_backendgl_sources_take(char **ppOut, size_t *pSize)
{
	std::string All;
	for(const auto &s : g_vSources)
	{
		All += s;
		All += '\0';
	}
	g_vSources.clear();
	*pSize = All.size();
	*ppOut = (char *)malloc(All.size() + 1);
	memcpy(*ppOut, All.data(), All.size());
}

// Overrides what glGetString returns for GL_VENDOR/GL_VERSION/GL_RENDERER
// (both sides read them through the wrapper); null pointers end it.
void cpp_backendgl_fake_strings(const char *pVendor, const char *pVersion, const char *pRenderer)
{
	g_FakeStrings = pVendor && pVersion && pRenderer;
	if(g_FakeStrings)
	{
		g_FakeVendor = pVendor;
		g_FakeVersion = pVersion;
		g_FakeRenderer = pRenderer;
	}
}

void cpp_backendgl_free(void *p) { free(p); }

} // extern "C"
