// Included first by the traced copies of the original backend sources: after
// <GL/glew.h> declared the real OpenGL 1.1 entry points, their names are
// redirected to the tracing wrappers of trace.cpp. Functions above 1.1 are
// called through GLEW's pointers, which trace.cpp swaps after glewInit.
#ifndef BACKENDGL_PARITY_GL_REDIRECT_H
#define BACKENDGL_PARITY_GL_REDIRECT_H

#include <GL/glew.h>

#define TW_GL11_FUNCS(X) \
	X(void, glViewport, (GLint a, GLint b, GLsizei c, GLsizei d), (a, b, c, d)) \
	X(void, glEnable, (GLenum a), (a)) \
	X(void, glDisable, (GLenum a), (a)) \
	X(void, glBlendFunc, (GLenum a, GLenum b), (a, b)) \
	X(void, glScissor, (GLint a, GLint b, GLsizei c, GLsizei d), (a, b, c, d)) \
	X(void, glBindTexture, (GLenum a, GLuint b), (a, b)) \
	X(void, glTexParameteri, (GLenum a, GLenum b, GLint c), (a, b, c)) \
	X(void, glTexParameterf, (GLenum a, GLenum b, GLfloat c), (a, b, c)) \
	X(void, glTexImage2D, (GLenum a, GLint b, GLint c, GLsizei d, GLsizei e, GLint f, GLenum g, GLenum h, const void *i), (a, b, c, d, e, f, g, h, i)) \
	X(void, glTexSubImage2D, (GLenum a, GLint b, GLint c, GLint d, GLsizei e, GLsizei f, GLenum g, GLenum h, const void *i), (a, b, c, d, e, f, g, h, i)) \
	X(void, glGenTextures, (GLsizei a, GLuint *b), (a, b)) \
	X(void, glDeleteTextures, (GLsizei a, const GLuint *b), (a, b)) \
	X(void, glClearColor, (GLfloat a, GLfloat b, GLfloat c, GLfloat d), (a, b, c, d)) \
	X(void, glClear, (GLbitfield a), (a)) \
	X(void, glReadBuffer, (GLenum a), (a)) \
	X(void, glGetIntegerv, (GLenum a, GLint *b), (a, b)) \
	X(void, glPixelStorei, (GLenum a, GLint b), (a, b)) \
	X(void, glReadPixels, (GLint a, GLint b, GLsizei c, GLsizei d, GLenum e, GLenum f, void *g), (a, b, c, d, e, f, g)) \
	X(void, glDrawArrays, (GLenum a, GLint b, GLsizei c), (a, b, c)) \
	X(void, glDrawElements, (GLenum a, GLsizei b, GLenum c, const void *d), (a, b, c, d)) \
	X(const GLubyte *, glGetString, (GLenum a), (a)) \
	X(void, glDepthMask, (GLboolean a), (a))

#define TW_DECLARE_TRACE(Ret, Name, Params, Args) extern "C" Ret GLAPIENTRY tw_trace_##Name Params;
TW_GL11_FUNCS(TW_DECLARE_TRACE)
#undef TW_DECLARE_TRACE

#ifndef TW_NO_GL_REDIRECT
#define glViewport tw_trace_glViewport
#define glEnable tw_trace_glEnable
#define glDisable tw_trace_glDisable
#define glBlendFunc tw_trace_glBlendFunc
#define glScissor tw_trace_glScissor
#define glBindTexture tw_trace_glBindTexture
#define glTexParameteri tw_trace_glTexParameteri
#define glTexParameterf tw_trace_glTexParameterf
#define glTexImage2D tw_trace_glTexImage2D
#define glTexSubImage2D tw_trace_glTexSubImage2D
#define glGenTextures tw_trace_glGenTextures
#define glDeleteTextures tw_trace_glDeleteTextures
#define glClearColor tw_trace_glClearColor
#define glClear tw_trace_glClear
#define glReadBuffer tw_trace_glReadBuffer
#define glGetIntegerv tw_trace_glGetIntegerv
#define glPixelStorei tw_trace_glPixelStorei
#define glReadPixels tw_trace_glReadPixels
#define glDrawArrays tw_trace_glDrawArrays
#define glDrawElements tw_trace_glDrawElements
#define glGetString tw_trace_glGetString
#define glDepthMask tw_trace_glDepthMask
#endif

#endif
