/* X11 windows with GLX 3.3 core contexts, kept apart from GLEW (whose
 * glxew.h turns the GLX 1.3 entry points into its own pointers). There are
 * no GL/glx.h headers on the build machine, so the few GLX prototypes are
 * declared here. */
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdlib.h>

typedef struct __GLXFBConfigRec *GLXFBConfig;
typedef struct __GLXcontextRec *GLXContext;
typedef XID GLXDrawable;
typedef XID GLXWindow;
extern GLXFBConfig *glXChooseFBConfig(Display *, int, const int *, int *);
extern XVisualInfo *glXGetVisualFromFBConfig(Display *, GLXFBConfig);
extern GLXWindow glXCreateWindow(Display *, GLXFBConfig, Window, const int *);
extern void glXDestroyWindow(Display *, GLXWindow);
extern int glXMakeContextCurrent(Display *, GLXDrawable, GLXDrawable, GLXContext);
extern void glXDestroyContext(Display *, GLXContext);
extern void glXSwapBuffers(Display *, GLXDrawable);
extern void (*glXGetProcAddressARB(const unsigned char *))(void);

#define GLX_RGBA_BIT 0x00000001
#define GLX_WINDOW_BIT 0x00000001
#define GLX_DOUBLEBUFFER 5
#define GLX_RED_SIZE 8
#define GLX_GREEN_SIZE 9
#define GLX_BLUE_SIZE 10
#define GLX_ALPHA_SIZE 11
#define GLX_DRAWABLE_TYPE 0x8010
#define GLX_RENDER_TYPE 0x8011
#define GLX_CONTEXT_MAJOR_VERSION_ARB 0x2091
#define GLX_CONTEXT_MINOR_VERSION_ARB 0x2092
#define GLX_CONTEXT_PROFILE_MASK_ARB 0x9126
#define GLX_CONTEXT_CORE_PROFILE_BIT_ARB 0x00000001

static Display *g_pDisplay = NULL;

struct SGlxWindow
{
	Window m_Window;
	GLXWindow m_GlxWindow;
	GLXContext m_Context;
};

int tw_glx_open_display(const char *pName)
{
	if(g_pDisplay)
		return 1;
	XInitThreads();
	g_pDisplay = XOpenDisplay(pName);
	return g_pDisplay != NULL;
}

void *tw_glx_window_open(int x, int y, int w, int h)
{
	int aAttribs[] = {GLX_DRAWABLE_TYPE, GLX_WINDOW_BIT, GLX_RENDER_TYPE, GLX_RGBA_BIT, GLX_RED_SIZE, 8, GLX_GREEN_SIZE, 8, GLX_BLUE_SIZE, 8, GLX_ALPHA_SIZE, 8, GLX_DOUBLEBUFFER, True, None};
	int aContext[] = {GLX_CONTEXT_MAJOR_VERSION_ARB, 3, GLX_CONTEXT_MINOR_VERSION_ARB, 3, GLX_CONTEXT_PROFILE_MASK_ARB, GLX_CONTEXT_CORE_PROFILE_BIT_ARB, None};
	typedef GLXContext (*FCreate)(Display *, GLXFBConfig, GLXContext, Bool, const int *);
	int Num = 0;
	GLXFBConfig *pConfigs = glXChooseFBConfig(g_pDisplay, DefaultScreen(g_pDisplay), aAttribs, &Num);
	if(!pConfigs || Num == 0)
		return NULL;
	GLXFBConfig Config = pConfigs[0];
	XFree(pConfigs);
	XVisualInfo *pVisual = glXGetVisualFromFBConfig(g_pDisplay, Config);
	XSetWindowAttributes Attr;
	Attr.colormap = XCreateColormap(g_pDisplay, RootWindow(g_pDisplay, pVisual->screen), pVisual->visual, AllocNone);
	Attr.border_pixel = 0;
	Attr.override_redirect = True;
	struct SGlxWindow *pWin = malloc(sizeof(*pWin));
	pWin->m_Window = XCreateWindow(g_pDisplay, RootWindow(g_pDisplay, pVisual->screen), x, y, w, h, 0, pVisual->depth, InputOutput, pVisual->visual, CWColormap | CWBorderPixel | CWOverrideRedirect, &Attr);
	XFree(pVisual);
	XMapWindow(g_pDisplay, pWin->m_Window);
	XSync(g_pDisplay, False);
	FCreate Create = (FCreate)glXGetProcAddressARB((const unsigned char *)"glXCreateContextAttribsARB");
	pWin->m_Context = Create(g_pDisplay, Config, NULL, True, aContext);
	if(!pWin->m_Context)
	{
		XDestroyWindow(g_pDisplay, pWin->m_Window);
		free(pWin);
		return NULL;
	}
	pWin->m_GlxWindow = glXCreateWindow(g_pDisplay, Config, pWin->m_Window, NULL);
	return pWin;
}

void tw_glx_window_close(void *p)
{
	struct SGlxWindow *pWin = p;
	glXMakeContextCurrent(g_pDisplay, None, None, NULL);
	glXDestroyContext(g_pDisplay, pWin->m_Context);
	glXDestroyWindow(g_pDisplay, pWin->m_GlxWindow);
	XDestroyWindow(g_pDisplay, pWin->m_Window);
	XSync(g_pDisplay, False);
	free(pWin);
}

int tw_glx_make_current(void *p)
{
	struct SGlxWindow *pWin = p;
	if(!pWin)
		return glXMakeContextCurrent(g_pDisplay, None, None, NULL);
	return glXMakeContextCurrent(g_pDisplay, pWin->m_GlxWindow, pWin->m_GlxWindow, pWin->m_Context);
}

void tw_glx_swap(void *p)
{
	struct SGlxWindow *pWin = p;
	glXSwapBuffers(g_pDisplay, pWin->m_GlxWindow);
}

/* SDL_GL_SetSwapInterval: 0 on success */
int tw_glx_swap_interval(int Interval)
{
	typedef int (*FMesa)(unsigned);
	FMesa Mesa = (FMesa)glXGetProcAddressARB((const unsigned char *)"glXSwapIntervalMESA");
	if(Mesa)
		return Mesa(Interval) == 0 ? 0 : -1;
	return -1;
}
